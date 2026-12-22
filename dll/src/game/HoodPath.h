#pragma once
#include <filesystem>

namespace ts2mp::hood_path {
    // Redirects every file access under <Documents>\EA Games\<game>\Neighborhoods to neighborhoodsDir.
    // Call before the game touches the folder (from OnStart); false if a file function could not be hooked.
    bool Install(const std::filesystem::path& neighborhoodsDir);
    // Any thread, after Install: later accesses go to neighborhoodsDir.
    void Retarget(const std::filesystem::path& neighborhoodsDir);
}
