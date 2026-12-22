#include "core/Paths.h"
#include <shlobj.h>
#include <string>

namespace ts2mp::paths {
    std::filesystem::path AppData()
    {
        PWSTR folder = nullptr;
        std::filesystem::path result;
        if (SUCCEEDED(SHGetKnownFolderPath(FOLDERID_RoamingAppData, 0, nullptr, &folder))) result = folder;
        CoTaskMemFree(folder);
        return result / L"TS2MP";
    }

    std::filesystem::path ServerDir(std::string_view host, uint16_t port)
    {
        std::string name;
        for (char c : host) {
            bool allowed = (c >= 'a' && c <= 'z') || (c >= 'A' && c <= 'Z') || (c >= '0' && c <= '9') || c == '.' || c == '-';
            name += allowed ? c : '_';
        }
        name += "_" + std::to_string(port);
        return AppData() / L"servers" / std::filesystem::path(name);
    }
}
