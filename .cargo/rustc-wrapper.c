/*
 * rustc-wrapper.exe — обёртка для rustc при сборке проекта (MinGW toolchain).
 *
 * Зачем: rustc для raw-dylib зависимостей (windows-sys, libloading и др.)
 * вызывает dlltool.exe, который ищется в PATH. В чистой системе PATH может
 * не содержать каталог MinGW, и сборка падает с
 *   error calling dlltool 'dlltool.exe': program not found.
 *
 * Обёртка добавляет каталог MinGW в PATH дочернего процесса rustc и
 * запускает rustc с теми же аргументами. Сделана на C (а не .cmd), потому
 * что командная строка rustc для windows-sys длиннее лимита cmd.exe (8191).
 *
 * Сборка:
 *   C:\Users\Public\mingw\mingw64\bin\gcc.exe -O2 -o rustc-wrapper.exe rustc-wrapper.c
 */
#include <windows.h>
#include <stdio.h>
#include <stdlib.h>
#include <wchar.h>

#define MINGW_BIN L"C:\\Users\\Public\\mingw\\mingw64\\bin"
#define PATH_CAP 32768
#define CMD_CAP 131072

/* Добавляет аргумент в командную строку с корректным экранированием
 * (правила CommandLineToArgvW). Возвращает новую длину или -1. */
static int append_arg(wchar_t *out, int len, int cap, const wchar_t *arg) {
    const wchar_t *p;
    int need_quotes = (*arg == L'\0');
    int backslashes = 0;

    for (p = arg; *p; ++p) {
        if (*p == L' ' || *p == L'\t' || *p == L'"') need_quotes = 1;
    }
    if (len > 0) {
        if (len + 1 >= cap) return -1;
        out[len++] = L' ';
    }
    if (!need_quotes) {
        for (p = arg; *p; ++p) {
            if (len + 1 >= cap) return -1;
            out[len++] = *p;
        }
        out[len] = L'\0';
        return len;
    }
    if (len + 1 >= cap) return -1;
    out[len++] = L'"';
    for (p = arg;; ++p) {
        if (*p == L'\\') {
            if (len + 1 >= cap) return -1;
            out[len++] = L'\\';
            ++backslashes;
        } else if (*p == L'"') {
            int k;
            for (k = 0; k < backslashes + 1; ++k) {
                if (len + 1 >= cap) return -1;
                out[len++] = L'\\';
            }
            if (len + 1 >= cap) return -1;
            out[len++] = L'"';
            backslashes = 0;
        } else if (*p == L'\0') {
            int k;
            for (k = 0; k < backslashes * 2; ++k) {
                if (len + 1 >= cap) return -1;
                out[len++] = L'\\';
            }
            break;
        } else {
            if (len + 1 >= cap) return -1;
            out[len++] = *p;
            backslashes = 0;
        }
    }
    if (len + 1 >= cap) return -1;
    out[len++] = L'"';
    out[len] = L'\0';
    return len;
}

int wmain(int argc, wchar_t **argv) {
    wchar_t *old_path = (wchar_t *)calloc(PATH_CAP, sizeof(wchar_t));
    wchar_t *new_path = (wchar_t *)calloc(PATH_CAP, sizeof(wchar_t));
    wchar_t *cmd = (wchar_t *)calloc(CMD_CAP, sizeof(wchar_t));
    DWORD n;
    int i, len = 0;
    STARTUPINFOW si;
    PROCESS_INFORMATION pi;
    DWORD exit_code = 1;

    if (!old_path || !new_path || !cmd) return 1;
    if (argc < 2) {
        fwprintf(stderr, L"rustc-wrapper: no rustc path given\n");
        return 1;
    }

    n = GetEnvironmentVariableW(L"PATH", old_path, PATH_CAP);
    if (n > 0 && n < PATH_CAP - 2) {
        _snwprintf(new_path, PATH_CAP, L"%ls;%ls", MINGW_BIN, old_path);
    } else {
        _snwprintf(new_path, PATH_CAP, L"%ls", MINGW_BIN);
    }
    new_path[PATH_CAP - 1] = L'\0';
    SetEnvironmentVariableW(L"PATH", new_path);

    for (i = 1; i < argc; ++i) {
        len = append_arg(cmd, len, CMD_CAP, argv[i]);
        if (len < 0) {
            fwprintf(stderr, L"rustc-wrapper: command line too long\n");
            return 1;
        }
    }

    ZeroMemory(&si, sizeof(si));
    si.cb = sizeof(si);
    ZeroMemory(&pi, sizeof(pi));
    if (!CreateProcessW(argv[1], cmd, NULL, NULL, TRUE, 0, NULL, NULL, &si, &pi)) {
        fwprintf(stderr, L"rustc-wrapper: failed to start rustc (error %lu)\n", GetLastError());
        return 1;
    }
    WaitForSingleObject(pi.hProcess, INFINITE);
    GetExitCodeProcess(pi.hProcess, &exit_code);
    CloseHandle(pi.hProcess);
    CloseHandle(pi.hThread);
    return (int)exit_code;
}
