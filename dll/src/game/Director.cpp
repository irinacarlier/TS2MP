#include <windows.h>
#include "core/Log.h"
#include "game/Gzcom.h"
#include "game/Mod.h"

namespace {
    HMODULE g_module;
    constexpr uint32_t kDirectorID = 0x54533250;  // "TS2P": unused by the game's directors

    class Director final : public cIGZCOMDirector, public cIGZFrameWorkHooks {
    public:
        bool QueryInterface(GZGUID iid, void** ppv) override
        {
            if (!ppv) return false;
            if (iid == kIID_cIGZCOMDirector || iid == kIID_cIGZUnknown) *ppv = static_cast<cIGZCOMDirector*>(this);
            else if (iid == kIID_cIGZFrameWorkHooks) *ppv = static_cast<cIGZFrameWorkHooks*>(this);
            else {
                *ppv = nullptr;
                return false;
            }
            AddRef();
            return true;
        }
        uint32_t AddRef() override { return ++refs_; }
        uint32_t Release() override { return RemoveRef(); }

        bool InitializeCOM(cIGZCOM* com, const cIGZString&) override
        {
            com_ = com;
            framework_ = com ? com->FrameWork() : nullptr;
            return com != nullptr;
        }
        bool OnStart(cIGZCOM* com) override
        {
            if (framework_) framework_->AddHook(static_cast<cIGZFrameWorkHooks*>(this));
            mod::OnStart(g_module, com);
            return true;
        }
        void EnumClassObjects(ClassObjectEnumerationCallback, void*) override {}
        bool GetClassObject(GZGUID, GZGUID, void** ppv) override
        {
            if (ppv) *ppv = nullptr;
            return false;
        }
        bool CanUnloadNow() override { return refs_ == 0; }
        bool OnUnload() override { return true; }
        uint32_t RefCount() override { return refs_; }
        uint32_t RemoveRef() override { return refs_ ? --refs_ : 0; }
        cIGZFrameWork* FrameWork() override { return framework_; }
        cIGZCOM* GZCOM() override { return com_; }
        uint32_t GetDirectorID() override { return kDirectorID; }
        bool GetLibraryPath(cIGZString& path) override
        {
            char buffer[MAX_PATH];
            DWORD n = GetModuleFileNameA(g_module, buffer, MAX_PATH);
            path.FromChar(buffer, n);
            return n != 0;
        }
        uint32_t GetHeapAllocatedSize() override { return 0; }
        void* DeletingDestructor(uint32_t) override { return this; }

        bool PreFrameWorkInit() override { return Hook("PreFrameWorkInit"); }
        bool PreAppInit() override { return Hook("PreAppInit"); }
        bool PostAppInit() override { return Hook("PostAppInit"); }
        bool PreAppShutdown() override { return Hook("PreAppShutdown"); }
        bool PostAppShutdown() override
        {
            Hook("PostAppShutdown");
            mod::OnShutdown();
            return true;
        }
        bool PostSystemServiceShutdown() override { return true; }
        bool AbortiveQuit() override { return Hook("AbortiveQuit"); }
        bool OnInstall() override { return true; }

    private:
        static bool Hook(const char* name)
        {
            ts2mp::log::Write("framework: %s", name);
            return true;
        }

        uint32_t refs_ = 0;
        cIGZCOM* com_ = nullptr;
        cIGZFrameWork* framework_ = nullptr;
    };

    Director g_director;
}

extern "C" cIGZCOMDirector* __cdecl GZDllGetGZCOMDirector()
{
    return &g_director;
}

BOOL WINAPI DllMain(HINSTANCE instance, DWORD reason, LPVOID)
{
    if (reason == DLL_PROCESS_ATTACH) {
        g_module = instance;
        DisableThreadLibraryCalls(instance);
    }
    return TRUE;
}
