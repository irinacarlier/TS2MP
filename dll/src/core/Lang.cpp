#include "core/Lang.h"
#include "core/Log.h"
#include <array>

namespace ts2mp {
    namespace {
        std::string_view Trim(std::string_view s)
        {
            while (!s.empty() && (s.front() == ' ' || s.front() == '\t')) s.remove_prefix(1);
            while (!s.empty() && (s.back() == ' ' || s.back() == '\t' || s.back() == '\r')) s.remove_suffix(1);
            return s;
        }

        std::string Unescape(std::string_view s)
        {
            std::string out;
            for (size_t i = 0; i < s.size(); ++i) {
                if (s[i] == '\\' && i + 1 < s.size() && s[i + 1] == 'n') {
                    out += '\n';
                    ++i;
                } else {
                    out += s[i];
                }
            }
            return out;
        }
    }

    std::optional<LangTable> LangTable::Parse(std::string_view utf8)
    {
        if (utf8.size() >= 3 && utf8.substr(0, 3) == "\xEF\xBB\xBF") utf8.remove_prefix(3);
        LangTable table;
        while (!utf8.empty()) {
            size_t end = utf8.find('\n');
            std::string_view line = Trim(utf8.substr(0, end));
            utf8 = end == std::string_view::npos ? std::string_view() : utf8.substr(end + 1);
            if (line.empty() || line.front() == '#') continue;
            size_t equals = line.find('=');
            if (equals == std::string_view::npos) return std::nullopt;
            std::string key(Trim(line.substr(0, equals)));
            if (key.empty() || !table.texts_.emplace(key, Unescape(Trim(line.substr(equals + 1)))).second) return std::nullopt;
        }
        return table;
    }

    const std::string* LangTable::Find(std::string_view key) const
    {
        auto it = texts_.find(key);
        return it == texts_.end() ? nullptr : &it->second;
    }

    std::vector<std::string> LangTable::Keys() const
    {
        std::vector<std::string> keys;
        for (const auto& entry : texts_) keys.push_back(entry.first);
        return keys;
    }

    std::string FormatText(std::string_view text, std::initializer_list<std::string_view> args)
    {
        std::string out;
        auto arg = args.begin();
        for (size_t i = 0; i < text.size(); ++i) {
            if (arg != args.end() && text[i] == '{' && i + 1 < text.size() && text[i + 1] == '}') {
                out += *arg++;
                ++i;
            } else {
                out += text[i];
            }
        }
        return out;
    }

    namespace lang {
        namespace {
            std::optional<LangTable> g_english;
            std::optional<LangTable> g_chosen;

            std::optional<LangTable> LoadResource(HMODULE self, const wchar_t* name)
            {
                HRSRC info = FindResourceW(self, name, MAKEINTRESOURCEW(10));
                HGLOBAL handle = info ? ::LoadResource(self, info) : nullptr;
                const char* data = handle ? static_cast<const char*>(LockResource(handle)) : nullptr;
                if (!data) return std::nullopt;
                return LangTable::Parse(std::string_view(data, SizeofResource(self, info)));
            }

            // HKCU\Software\Electronic Arts\The Sims 2 Ultimate Collection 25\1.0 "language": STR# code minus one
            // (2 with the game in French, observed 2026-12-14).
            int GameLanguageCode()
            {
                DWORD value = 0, size = sizeof value;
                if (RegGetValueW(HKEY_CURRENT_USER, L"Software\\Electronic Arts\\The Sims 2 Ultimate Collection 25\\1.0",
                                 L"language", RRF_RT_REG_DWORD, nullptr, &value, &size) != ERROR_SUCCESS)
                    return 1;
                return static_cast<int>(value) + 1;
            }

            const wchar_t* ResourceForCode(int code)
            {
                switch (code) {
                case 3: return L"LANG_FR";
                case 4: return L"LANG_DE";
                case 6: return L"LANG_ES";
                default: return L"LANG_EN";
                }
            }
        }

        void Init(HMODULE self)
        {
            g_english = LoadResource(self, L"LANG_EN");
            int code = GameLanguageCode();
            g_chosen = LoadResource(self, ResourceForCode(code));
            log::Write("lang: game language code %d", code);
        }

        std::string Text(std::string_view key, std::initializer_list<std::string_view> args)
        {
            for (const auto* table : {&g_chosen, &g_english})
                if (*table)
                    if (const std::string* text = (*table)->Find(key)) return FormatText(*text, args);
            return std::string(key);
        }
    }
}
