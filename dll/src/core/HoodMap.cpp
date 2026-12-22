#include "core/HoodMap.h"
#include <cwctype>
#include <windows.h>

namespace ts2mp {
    namespace {
        std::wstring Normalize(std::wstring_view path)
        {
            std::wstring out(path);
            for (wchar_t& c : out)
                if (c == L'/') c = L'\\';
            if (!out.empty()) CharLowerBuffW(out.data(), static_cast<DWORD>(out.size()));
            return out;
        }

        bool Climbs(std::wstring_view rest)
        {
            size_t at = 0;
            while (at <= rest.size()) {
                size_t end = rest.find(L'\\', at);
                if (end == std::wstring_view::npos) end = rest.size();
                if (rest.substr(at, end - at) == L"..") return true;
                at = end + 1;
            }
            return false;
        }
    }

    HoodMap::HoodMap(std::wstring_view documents, std::wstring_view target) : documents_(Normalize(documents)), target_(target)
    {
        if (!documents_.empty() && documents_.back() != L'\\') documents_ += L'\\';
        while (!target_.empty() && (target_.back() == L'\\' || target_.back() == L'/')) target_.pop_back();
    }

    std::optional<std::wstring> HoodMap::Map(std::wstring_view path) const
    {
        std::wstring low = Normalize(path);
        constexpr std::wstring_view kGames = L"ea games\\";
        constexpr std::wstring_view kHoods = L"\\neighborhoods";
        if (documents_.empty() || low.compare(0, documents_.size(), documents_) != 0) return std::nullopt;
        size_t at = documents_.size();
        if (low.compare(at, kGames.size(), kGames) != 0) return std::nullopt;
        at += kGames.size();
        size_t game = low.find(L'\\', at);
        if (game == std::wstring::npos || game == at) return std::nullopt;
        if (low.compare(game, kHoods.size(), kHoods) != 0) return std::nullopt;
        size_t rest = game + kHoods.size();
        if (rest < low.size() && low[rest] != L'\\') return std::nullopt;
        std::wstring tail(path.substr(rest));
        for (wchar_t& c : tail)
            if (c == L'/') c = L'\\';
        if (Climbs(tail)) return std::nullopt;
        return target_ + tail;
    }
}

namespace ts2mp {
    std::optional<std::string> ToAnsiExact(std::wstring_view path, unsigned codePage)
    {
        if (path.empty()) return std::string();
        BOOL used = FALSE;
        int n = WideCharToMultiByte(codePage, WC_NO_BEST_FIT_CHARS, path.data(), static_cast<int>(path.size()), nullptr, 0, nullptr, &used);
        if (n <= 0 || used) return std::nullopt;
        std::string out(n, 0);
        WideCharToMultiByte(codePage, WC_NO_BEST_FIT_CHARS, path.data(), static_cast<int>(path.size()), out.data(), n, nullptr, &used);
        if (used) return std::nullopt;
        return out;
    }
}
