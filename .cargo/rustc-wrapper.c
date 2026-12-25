/*
 * rustc-wrapper.exe — a wrapper around rustc when building the project (MinGW toolchain).
 *
 * Why: for raw-dylib dependencies (windows-sys, libloading, etc.) rustc
 * invokes dlltool.exe, which is looked up in PATH. On a clean system PATH may
 * not contain the MinGW directory, and the build fails with
 *   error calling dlltool 'dlltool.exe': program not found.
 *
 * The wrapper prepends the MinGW directory to the PATH of the child rustc
 * process and launches rustc with the same arguments. It is written in C
 * (rather than .cmd) because the rustc command line for windows-sys exceeds
 * the cmd.exe limit (8191 characters).
 *
 * Build:
 *   C:\Users\Public\mingw\mingw64\bin\gcc.exe -O2 -o rustc-wrapper.exe rustc-wrapper.c
 */
#include <windows.h>
#include <stdio.h>
#include <stdlib.h>
#include <wchar.h>

#define MINGW_BIN L"C:\\Users\\Public\\mingw\\mingw64\\bin"
#define PATH_CAP 32768
#define CMD_CAP 131072

/* Appends an argument to a command line with proper escaping
 * (CommandLineToArgvW rules). Returns the new length, or -1. */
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
