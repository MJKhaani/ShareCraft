#pragma once
#include <string>
#include <string_view>
#include <vector>
#include <utility>
#include <cstddef>

namespace sharecraft {
constexpr size_t max_paths = 1024;
constexpr size_t max_command = 32766; // CreateProcessW limit includes terminating NUL.

// Windows CRT-compatible quoting. Always quote, including the executable.
// Backslashes immediately before a quote or closing quote must be doubled.
inline std::wstring quote(std::wstring_view arg) {
    std::wstring result = L"\"";
    size_t slashes = 0;
    for (wchar_t c : arg) {
        if (c == L'\\') { ++slashes; continue; }
        if (c == L'"') result.append(slashes * 2 + 1, L'\\');
        else result.append(slashes, L'\\');
        slashes = 0;
        result += c;
    }
    result.append(slashes * 2, L'\\');
    result += L'"';
    return result;
}
inline bool make_command(std::wstring_view executable,
                         const std::vector<std::wstring>& paths,
                         std::wstring& result) {
    result.clear();
    if (executable.empty() || paths.empty() || paths.size() > max_paths ||
        executable.size() > max_command || executable.find(L'\0') != std::wstring_view::npos)
        return false;
    std::wstring next = quote(executable) + L" --";
    for (const auto& path : paths) {
        if (path.empty() || path.size() > max_command || path.find(L'\0') != std::wstring::npos)
            return false;
        auto escaped = quote(path);
        if (next.size() + 1 + escaped.size() > max_command) return false;
        next += L' ';
        next += escaped;
    }
    result = std::move(next);
    return true;
}
}
