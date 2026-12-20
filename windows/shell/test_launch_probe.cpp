// CTest-only executable built next to the Explorer DLL. Records its argv;
// never packaged or installed as the ShareCraft desktop.
#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include <filesystem>
#include <fstream>
#include <string>

int wmain(int argc, wchar_t** argv) {
    std::wstring output(32768, L'\0');
    const auto length = GetEnvironmentVariableW(L"SHARECRAFT_SHELL_TEST_OUTPUT",
        output.data(), static_cast<DWORD>(output.size()));
    if (!length || length >= output.size()) return 1;
    output.resize(length);
    const std::filesystem::path pending(output + L".partial");
    std::ofstream file(pending, std::ios::binary);
    for (int i = 1; i < argc; ++i) {
        const std::wstring argument(argv[i]);
        file.write(reinterpret_cast<const char*>(argument.c_str()),
                   static_cast<std::streamsize>((argument.size() + 1) * sizeof(wchar_t)));
    }
    file.close();
    if (!file) return 2;
    return MoveFileExW(pending.c_str(), output.c_str(), MOVEFILE_WRITE_THROUGH) ? 0 : 3;
}
