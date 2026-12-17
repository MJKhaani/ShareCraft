#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include <shellapi.h>
#include <shobjidl.h>
#include <wrl/client.h>
#include <iostream>
#include "command_line.h"

using Microsoft::WRL::ComPtr;
#define CHECK(x) do { if (!(x)) { std::cerr << "failed at line " << __LINE__ << ": " << #x << "\n"; return 1; } } while (0)
int wmain(int argc, wchar_t** argv) {
    const std::wstring exe = L"C:\\Program Files\\ShareCraft\\sharecraft-desktop.exe";
    const std::vector<std::wstring> paths = {L"C:\\a file.txt", L"C:\\folder\\", L"C:\\Unicode \u03a9.txt",
        L"C:\\a&b%test.txt", L"C:\\test\\\"quoted"};
    std::wstring command;
    CHECK(sharecraft::make_command(exe, paths, command));
    int count = 0;
    auto** parsed = CommandLineToArgvW(command.c_str(), &count);
    CHECK(parsed && count == static_cast<int>(paths.size() + 2));
    CHECK(exe == parsed[0] && std::wstring(parsed[1]) == L"--");
    for (size_t i = 0; i < paths.size(); ++i) CHECK(paths[i] == parsed[i + 2]);
    LocalFree(parsed);
    CHECK(!sharecraft::make_command(exe, {}, command));
    CHECK(!sharecraft::make_command(exe, std::vector<std::wstring>(1025, L"C:\\a"), command));
    CHECK(!sharecraft::make_command(exe, {std::wstring(32767, L'a')}, command));
    CHECK(!sharecraft::make_command(exe, {std::wstring(L"a\0b", 3)}, command));

    CHECK(argc == 2);
    const auto dll = LoadLibraryW(argv[1]);
    CHECK(dll);
    using GetClass = HRESULT (WINAPI*)(REFCLSID, REFIID, void**);
    using CanUnload = HRESULT (WINAPI*)();
    auto get_class = reinterpret_cast<GetClass>(GetProcAddress(dll, "DllGetClassObject"));
    auto unload = reinterpret_cast<CanUnload>(GetProcAddress(dll, "DllCanUnloadNow"));
    CHECK(get_class && unload && unload() == S_OK);
    const CLSID id = {0x7b7df747,0x6f6b,0x4f7c,{0xab,0x37,0xac,0x9a,0xc5,0x6b,0xb7,0xa1}};
    ComPtr<IClassFactory> factory;
    CHECK(SUCCEEDED(get_class(id, IID_IClassFactory, reinterpret_cast<void**>(factory.GetAddressOf()))));
    CHECK(unload() == S_FALSE);
    ComPtr<IExplorerCommand> handler;
    CHECK(SUCCEEDED(factory->CreateInstance(nullptr, __uuidof(IExplorerCommand),
        reinterpret_cast<void**>(handler.GetAddressOf()))));
    PWSTR title = nullptr;
    CHECK(SUCCEEDED(handler->GetTitle(nullptr, &title)));
    CHECK(title && std::wstring(title) == L"Send with ShareCraft");
    CoTaskMemFree(title);
    PWSTR icon = nullptr;
    CHECK(SUCCEEDED(handler->GetIcon(nullptr, &icon)));
    CHECK(icon && std::wstring(icon).find(L",-101") != std::wstring::npos);
    CoTaskMemFree(icon);
    GUID canonical{};
    CHECK(SUCCEEDED(handler->GetCanonicalName(&canonical)) && canonical == id);
    EXPCMDSTATE state{};
    CHECK(SUCCEEDED(handler->GetState(nullptr, FALSE, &state)) && state == ECS_HIDDEN);
    CHECK(handler->Invoke(nullptr, nullptr) == E_INVALIDARG);
    handler.Reset(); factory.Reset();
    CHECK(unload() == S_OK);
    FreeLibrary(dll);
    return 0;
}
