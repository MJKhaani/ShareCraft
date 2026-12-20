#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include <shellapi.h>
#include <shlobj.h>
#include <shobjidl.h>
#include <wrl/client.h>
#include <iostream>
#include <filesystem>
#include <fstream>
#include <iterator>
#include <memory>
#include "command_line.h"

using Microsoft::WRL::ComPtr;
#define CHECK(x) do { if (!(x)) { std::cerr << "failed at line " << __LINE__ << ": " << #x << "\n"; return 1; } } while (0)
namespace {
struct Apartment {
    HRESULT status = CoInitializeEx(nullptr, COINIT_APARTMENTTHREADED);
    ~Apartment() { if (SUCCEEDED(status)) CoUninitialize(); }
};
struct TemporaryDirectory {
    std::filesystem::path path;
    ~TemporaryDirectory() {
        if (!path.empty()) {
            std::error_code error;
            std::filesystem::remove_all(path, error);
        }
    }
};
struct TestOutput {
    ~TestOutput() { SetEnvironmentVariableW(L"SHARECRAFT_SHELL_TEST_OUTPUT", nullptr); }
};
int check_mixed_selection(IExplorerCommand& handler) {
    Apartment apartment;
    CHECK(SUCCEEDED(apartment.status));
    GUID id{};
    CHECK(SUCCEEDED(CoCreateGuid(&id)));
    wchar_t unique[40]{};
    CHECK(StringFromGUID2(id, unique, 40));
    TemporaryDirectory temp{std::filesystem::temp_directory_path() / unique};
    CHECK(std::filesystem::create_directory(temp.path));
    const auto folder = temp.path / L"folder \u03a9 & space";
    const auto file = temp.path / L"file % space.txt";
    CHECK(std::filesystem::create_directory(folder));
    { std::ofstream stream(file); CHECK(stream.good()); stream << "dummy"; }
    const auto output = temp.path / L"invocation.bin";
    CHECK(SetEnvironmentVariableW(L"SHARECRAFT_SHELL_TEST_OUTPUT", output.c_str()));
    TestOutput reset;

    PIDLIST_ABSOLUTE file_id = nullptr, folder_id = nullptr;
    auto result = SHParseDisplayName(file.c_str(), nullptr, &file_id, 0, nullptr);
    std::unique_ptr<void, decltype(&CoTaskMemFree)> file_owner(file_id, CoTaskMemFree);
    CHECK(SUCCEEDED(result));
    result = SHParseDisplayName(folder.c_str(), nullptr, &folder_id, 0, nullptr);
    std::unique_ptr<void, decltype(&CoTaskMemFree)> folder_owner(folder_id, CoTaskMemFree);
    CHECK(SUCCEEDED(result));
    PCIDLIST_ABSOLUTE entries[]{file_id, folder_id};
    ComPtr<IShellItemArray> selection;
    CHECK(SUCCEEDED(SHCreateShellItemArrayFromIDLists(2, entries, selection.GetAddressOf())));
    EXPCMDSTATE state{};
    CHECK(SUCCEEDED(handler.GetState(selection.Get(), FALSE, &state)) && state == ECS_ENABLED);
    CHECK(SUCCEEDED(handler.Invoke(selection.Get(), nullptr)));

    for (int attempt = 0; attempt < 100 && !std::filesystem::exists(output); ++attempt) Sleep(50);
    std::ifstream recorded(output, std::ios::binary);
    CHECK(recorded.good());
    const std::string actual{std::istreambuf_iterator<char>(recorded), std::istreambuf_iterator<char>()};
    // Explorer is free to normalize path spelling (including case and
    // short/long names) and the array defines the actual selection order.
    // Assert each exact argument against the shell's own filesystem path,
    // and independently prove that the array represents both fixture items.
    DWORD selected_count = 0;
    CHECK(SUCCEEDED(selection->GetCount(&selected_count)) && selected_count == 2);
    std::wstring expected = L"--";
    expected.push_back(L'\0');
    bool found_file = false, found_folder = false;
    for (DWORD i = 0; i < selected_count; ++i) {
        ComPtr<IShellItem> item;
        CHECK(SUCCEEDED(selection->GetItemAt(i, item.GetAddressOf())) && item);
        PWSTR raw = nullptr;
        const auto hr = item->GetDisplayName(SIGDN_FILESYSPATH, &raw);
        std::unique_ptr<void, decltype(&CoTaskMemFree)> owner(raw, CoTaskMemFree);
        CHECK(SUCCEEDED(hr) && raw && *raw);
        std::error_code error;
        if (std::filesystem::equivalent(raw, file, error) && !error) found_file = true;
        else {
            error.clear();
            CHECK(std::filesystem::equivalent(raw, folder, error) && !error);
            found_folder = true;
        }
        expected.append(raw);
        expected.push_back(L'\0');
    }
    CHECK(found_file && found_folder);
    const std::string expected_bytes(reinterpret_cast<const char*>(expected.data()),
                                     expected.size() * sizeof(wchar_t));
    if (actual != expected_bytes) {
        size_t mismatch = 0;
        while (mismatch < actual.size() && mismatch < expected_bytes.size() &&
               actual[mismatch] == expected_bytes[mismatch]) ++mismatch;
        std::cerr << "argv byte mismatch at " << mismatch << ", actual size "
                  << actual.size() << ", expected size " << expected_bytes.size() << "\n";
    }
    CHECK(actual == expected_bytes);
    std::cout << "Explorer command staged a real mixed file/folder selection with exact arguments.\n";
    return 0;
}
} // namespace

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
    CHECK(check_mixed_selection(*handler.Get()) == 0);
    handler.Reset(); factory.Reset();
    CHECK(unload() == S_OK);
    FreeLibrary(dll);
    return 0;
}
