#pragma once
#include <windows.h>

class cIGZCOM;

namespace mod {
    void OnStart(HMODULE self, cIGZCOM* com);
    void OnShutdown();
}
