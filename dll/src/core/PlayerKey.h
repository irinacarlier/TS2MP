#pragma once
#include "core/Ed25519.h"
#include <filesystem>
#include <optional>

namespace ts2mp {
    // %APPDATA%\TS2MP\identity.key: one line, the 32-byte Ed25519 seed as 64 hex characters. A missing or invalid
    // file is replaced by a new random key (written to .tmp, then renamed). Nothing only if that fails.
    std::optional<ed25519::Seed> LoadOrCreatePlayerKey(const std::filesystem::path& file);
}
