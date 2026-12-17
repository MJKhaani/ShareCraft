#define WIN32_LEAN_AND_MEAN
#define NOMINMAX
#include <windows.h>
#include <shobjidl.h>
#include <shlwapi.h>
#include <wrl/client.h>
#include <atomic>
#include <memory>
#include <new>
#include <string>
#include <vector>
#include "command_line.h"

using Microsoft::WRL::ComPtr;
namespace {
constexpr CLSID command_id = {0x7b7df747,0x6f6b,0x4f7c,{0xab,0x37,0xac,0x9a,0xc5,0x6b,0xb7,0xa1}};
HMODULE module_handle = nullptr;
std::atomic<long> objects{0}, locks{0};
struct TaskFree { void operator()(wchar_t* p) const noexcept { CoTaskMemFree(p); } };

HRESULT module_path(std::wstring& path) {
    std::vector<wchar_t> buffer(32768);
    const DWORD length = GetModuleFileNameW(module_handle, buffer.data(), static_cast<DWORD>(buffer.size()));
    if (!length) return HRESULT_FROM_WIN32(GetLastError());
    if (length >= buffer.size()) return HRESULT_FROM_WIN32(ERROR_FILENAME_EXCED_RANGE);
    path.assign(buffer.data(), length);
    return S_OK;
}

class Command final : public IExplorerCommand {
    std::atomic<ULONG> refs{1};
public:
    Command() { ++objects; }
    ~Command() { --objects; }
    HRESULT STDMETHODCALLTYPE QueryInterface(REFIID iid, void** out) noexcept override {
        if (!out) return E_POINTER;
        *out = nullptr;
        if (iid != IID_IUnknown && iid != __uuidof(IExplorerCommand)) return E_NOINTERFACE;
        *out = static_cast<IExplorerCommand*>(this); AddRef(); return S_OK;
    }
    ULONG STDMETHODCALLTYPE AddRef() noexcept override { return ++refs; }
    ULONG STDMETHODCALLTYPE Release() noexcept override {
        const auto remaining = --refs;
        if (!remaining) delete this;
        return remaining;
    }
    HRESULT STDMETHODCALLTYPE GetTitle(IShellItemArray*, PWSTR* out) noexcept override {
        if (!out) return E_POINTER;
        *out = nullptr;
        return SHStrDupW(L"Send with ShareCraft", out);
    }
    HRESULT STDMETHODCALLTYPE GetIcon(IShellItemArray*, PWSTR* out) noexcept override {
        if (!out) return E_POINTER;
        *out = nullptr;
        try {
            std::wstring path;
            const HRESULT hr = module_path(path);
            if (FAILED(hr)) return hr;
            path += L",-101";
            return SHStrDupW(path.c_str(), out);
        } catch (...) { return E_OUTOFMEMORY; }
    }
    HRESULT STDMETHODCALLTYPE GetToolTip(IShellItemArray*, PWSTR* out) noexcept override {
        if (!out) return E_POINTER;
        *out = nullptr;
        return SHStrDupW(L"Review selected files in ShareCraft before sending.", out);
    }
    HRESULT STDMETHODCALLTYPE GetCanonicalName(GUID* out) noexcept override {
        if (!out) return E_POINTER;
        *out = command_id; return S_OK;
    }
    HRESULT STDMETHODCALLTYPE GetState(IShellItemArray* items, BOOL, EXPCMDSTATE* out) noexcept override {
        if (!out) return E_POINTER;
        *out = ECS_HIDDEN;
        if (!items) return S_OK;
        DWORD count = 0;
        if (FAILED(items->GetCount(&count)) || !count) return S_OK;
        // No filesystem lookup, process launch, network or credential work on
        // Explorer's menu-construction path. Validate actual items on Invoke.
        *out = count <= sharecraft::max_paths ? ECS_ENABLED : ECS_DISABLED;
        return S_OK;
    }
    HRESULT STDMETHODCALLTYPE Invoke(IShellItemArray* items, IBindCtx*) noexcept override {
        if (!items) return E_INVALIDARG;
        try {
            DWORD count = 0;
            HRESULT hr = items->GetCount(&count);
            if (FAILED(hr)) return hr;
            if (!count || count > sharecraft::max_paths) return HRESULT_FROM_WIN32(ERROR_BUFFER_OVERFLOW);
            std::vector<std::wstring> paths;
            paths.reserve(count);
            size_t raw_chars = 0;
            for (DWORD i = 0; i < count; ++i) {
                ComPtr<IShellItem> item;
                hr = items->GetItemAt(i, &item);
                if (FAILED(hr)) return hr;
                if (!item) return E_UNEXPECTED;
                PWSTR value = nullptr;
                hr = item->GetDisplayName(SIGDN_FILESYSPATH, &value);
                std::unique_ptr<wchar_t, TaskFree> owner(value);
                // Reject the whole selection rather than silently dropping virtual items.
                if (FAILED(hr) || !value || !*value) return HRESULT_FROM_WIN32(ERROR_NOT_SUPPORTED);
                const size_t length = wcsnlen_s(value, sharecraft::max_command + 1);
                if (length > sharecraft::max_command || raw_chars + length > sharecraft::max_command)
                    return HRESULT_FROM_WIN32(ERROR_BUFFER_OVERFLOW);
                raw_chars += length;
                paths.emplace_back(value, length);
            }
            std::wstring executable;
            hr = module_path(executable);
            if (FAILED(hr)) return hr;
            const auto separator = executable.find_last_of(L"\\/");
            if (separator == std::wstring::npos) return E_UNEXPECTED;
            const std::wstring directory = executable.substr(0, separator);
            executable = directory + L"\\sharecraft-desktop.exe";
            std::wstring command;
            if (!sharecraft::make_command(executable, paths, command))
                return HRESULT_FROM_WIN32(ERROR_BUFFER_OVERFLOW);
            // Direct process launch with explicit executable path, no shell.
            // Rust's launch argument parser and authenticated instance IPC stage
            // these paths; no transfer, identity unlock or consent is implicit.
            STARTUPINFOW startup{};
            startup.cb = sizeof(startup);
            PROCESS_INFORMATION process{};
            if (!CreateProcessW(executable.c_str(), command.data(), nullptr, nullptr,
                                FALSE, CREATE_NO_WINDOW, nullptr, directory.c_str(),
                                &startup, &process))
                return HRESULT_FROM_WIN32(GetLastError());
            CloseHandle(process.hThread);
            CloseHandle(process.hProcess);
            return S_OK;
        } catch (const std::bad_alloc&) { return E_OUTOFMEMORY; }
          catch (...) { return E_FAIL; }
    }
    HRESULT STDMETHODCALLTYPE GetFlags(EXPCMDFLAGS* out) noexcept override {
        if (!out) return E_POINTER;
        *out = ECF_DEFAULT; return S_OK;
    }
    HRESULT STDMETHODCALLTYPE EnumSubCommands(IEnumExplorerCommand** out) noexcept override {
        if (!out) return E_POINTER;
        *out = nullptr; return E_NOTIMPL;
    }
};

class Factory final : public IClassFactory {
    std::atomic<ULONG> refs{1};
public:
    Factory() { ++objects; }
    ~Factory() { --objects; }
    HRESULT STDMETHODCALLTYPE QueryInterface(REFIID iid, void** out) noexcept override {
        if (!out) return E_POINTER;
        *out = nullptr;
        if (iid != IID_IUnknown && iid != IID_IClassFactory) return E_NOINTERFACE;
        *out = static_cast<IClassFactory*>(this); AddRef(); return S_OK;
    }
    ULONG STDMETHODCALLTYPE AddRef() noexcept override { return ++refs; }
    ULONG STDMETHODCALLTYPE Release() noexcept override {
        const auto remaining = --refs;
        if (!remaining) delete this;
        return remaining;
    }
    HRESULT STDMETHODCALLTYPE CreateInstance(IUnknown* outer, REFIID iid, void** out) noexcept override {
        if (!out) return E_POINTER;
        *out = nullptr;
        if (outer) return CLASS_E_NOAGGREGATION;
        auto* command = new (std::nothrow) Command;
        if (!command) return E_OUTOFMEMORY;
        const auto hr = command->QueryInterface(iid, out);
        command->Release(); return hr;
    }
    HRESULT STDMETHODCALLTYPE LockServer(BOOL lock) noexcept override {
        if (lock) ++locks;
        else {
            long current = locks.load();
            while (current > 0 && !locks.compare_exchange_weak(current, current - 1)) {}
            if (current <= 0) return E_UNEXPECTED;
        }
        return S_OK;
    }
};
}

BOOL WINAPI DllMain(HINSTANCE module, DWORD reason, LPVOID) {
    if (reason == DLL_PROCESS_ATTACH) module_handle = module;
    return TRUE;
}
extern "C" HRESULT __stdcall DllGetClassObject(REFCLSID id, REFIID iid, void** out) {
    if (!out) return E_POINTER;
    *out = nullptr;
    if (id != command_id) return CLASS_E_CLASSNOTAVAILABLE;
    auto* factory = new (std::nothrow) Factory;
    if (!factory) return E_OUTOFMEMORY;
    const auto hr = factory->QueryInterface(iid, out);
    factory->Release(); return hr;
}
extern "C" HRESULT __stdcall DllCanUnloadNow() {
    return objects.load() == 0 && locks.load() == 0 ? S_OK : S_FALSE;
}
