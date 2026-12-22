#pragma once
#include <windows.h>

namespace ts2mp::assets {
    // Game thread, once the package system exists: writes the embedded logo package under AppData and opens it in the
    // game's package system, so the neighborhood menu animates the TS2MP plumbobs.
    bool OpenLogoPackage(HMODULE self);
}
