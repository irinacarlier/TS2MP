// GZCOM interfaces of Sims2EP9.exe 1.18.0.187. Only slot order matters (MSVC x86, declaration order, __thiscall).
#pragma once
#include <cstdint>

using GZGUID = uint32_t;

constexpr GZGUID kIID_cIGZUnknown = 0x00000001;
constexpr GZGUID kIID_cIGZCOMDirector = 0xA21EE941;
constexpr GZGUID kIID_cIGZFrameWorkHooks = 0x03FA40BF;

class cIGZUnknown {
public:
    virtual bool QueryInterface(GZGUID iid, void** ppv) = 0;  // 0
    virtual uint32_t AddRef() = 0;                            // 1
    virtual uint32_t Release() = 0;                           // 2
};

// Slot 3 FromChar(text, length), as called by cRZCOMDllDirector::GetLibraryPath.
class cIGZString : public cIGZUnknown {
public:
    virtual void FromChar(const char* text, uint32_t length) = 0;  // 3
};

// Runtime-verified 2026-12-14: slots 3-5 at startup, 6-8 at shutdown.
class cIGZFrameWorkHooks : public cIGZUnknown {
public:
    virtual bool PreFrameWorkInit() = 0;           // 3
    virtual bool PreAppInit() = 0;                 // 4
    virtual bool PostAppInit() = 0;                // 5
    virtual bool PreAppShutdown() = 0;             // 6
    virtual bool PostAppShutdown() = 0;            // 7
    virtual bool PostSystemServiceShutdown() = 0;  // 8
    virtual bool AbortiveQuit() = 0;               // 9 (never seen)
    virtual bool OnInstall() = 0;                  // 10 (never seen)
};

class cIGZFrameWork : public cIGZUnknown {
public:
    virtual bool AddSystemService(cIGZUnknown*) = 0;                 // 3
    virtual bool RemoveSystemService(cIGZUnknown*) = 0;              // 4
    virtual bool GetSystemService(GZGUID clsid, GZGUID iid, void**) = 0;  // 5
    virtual bool EnumSystemServices(void*, void*, void*) = 0;        // 6
    virtual bool AddHook(cIGZFrameWorkHooks* hooks) = 0;             // 7 (cGZFramework 0xA014229A)
    virtual bool RemoveHook(cIGZFrameWorkHooks* hooks) = 0;          // 8
    virtual void Unused9() = 0;
    virtual void Unused10() = 0;
    virtual void Unused11() = 0;
    virtual void Unused12() = 0;
    virtual void Unused13() = 0;
    virtual void Unused14() = 0;
    virtual void Unused15() = 0;
    virtual void Unused16() = 0;
    virtual void Unused17() = 0;
    virtual void Unused18() = 0;
    virtual void Quit(int code) = 0;  // 19 (cGZFrameWork 0xA01431FC): PostQuitMessage(code) or deferred to the loop
};

using ClassObjectEnumerationCallback = void(__cdecl*)(GZGUID clsid, uint32_t unknown, void* context);

class cIGZCOM : public cIGZUnknown {
public:
    virtual bool GetClassObject(GZGUID clsid, GZGUID iid, void** ppv) = 0;  // 3 (0xA0145702)
    virtual cIGZFrameWork* FrameWork() = 0;                                 // 4 (0xA0145520)
};

// cGZCOMLibrary::Load (0xA01458B4): LoadLibrary, GZDllGetGZCOMDirector, InitializeCOM, OnStart.
class cIGZCOMDirector : public cIGZUnknown {
public:
    virtual bool InitializeCOM(cIGZCOM* com, const cIGZString& libraryPath) = 0;        // 3 (RET 8)
    virtual bool OnStart(cIGZCOM* com) = 0;                                              // 4
    virtual void EnumClassObjects(ClassObjectEnumerationCallback cb, void* context) = 0;  // 5
    virtual bool GetClassObject(GZGUID clsid, GZGUID iid, void** ppv) = 0;              // 6
    virtual bool CanUnloadNow() = 0;                                                     // 7
    virtual bool OnUnload() = 0;                                                         // 8
    virtual uint32_t RefCount() = 0;                                                     // 9
    virtual uint32_t RemoveRef() = 0;                                                    // 10
    virtual cIGZFrameWork* FrameWork() = 0;                                              // 11
    virtual cIGZCOM* GZCOM() = 0;                                                        // 12
    virtual uint32_t GetDirectorID() = 0;                                                // 13
    virtual bool GetLibraryPath(cIGZString& path) = 0;                                   // 14
    virtual uint32_t GetHeapAllocatedSize() = 0;                                         // 15
    // Scalar deleting destructor, declared as a plain virtual so MSVC adds no extra slot.
    virtual void* DeletingDestructor(uint32_t flags) = 0;  // 16
};
