/*
 * windres.exe shim for the local toolchain.
 *
 * The MSYS2 GCC toolchain on this machine ships a broken cc1.exe, so GNU
 * windres' default preprocessing step ("gcc -E") fails. This wrapper simply
 * prepends clang preprocessing options and forwards to the real GNU windres,
 * which emits a single .rsrc section that GNU ld links correctly.
 */
#include <process.h>
#include <stdio.h>
#include <stdlib.h>
#include <wchar.h>

#define REAL_WINDRES L"D:\\develop\\msys2\\mingw64\\bin\\windres.exe"

int wmain(int argc, wchar_t **argv) {
    const wchar_t *extra[] = {
        L"--preprocessor=clang",
        L"--preprocessor-arg=-E",
        L"--preprocessor-arg=-xc-header",
        L"--preprocessor-arg=-DRC_INVOKED",
    };
    int extra_count = (int)(sizeof(extra) / sizeof(extra[0]));
    int total = 1 + extra_count + (argc > 1 ? argc - 1 : 0);
    wchar_t **args = (wchar_t **)calloc((size_t)total + 1, sizeof(wchar_t *));
    if (!args) {
        return 1;
    }
    int index = 0;
    args[index++] = (wchar_t *)REAL_WINDRES;
    for (int i = 0; i < extra_count; i++) {
        args[index++] = (wchar_t *)extra[i];
    }
    for (int i = 1; i < argc; i++) {
        args[index++] = argv[i];
    }
    args[index] = NULL;

    intptr_t status = _wspawnv(_P_WAIT, REAL_WINDRES, (const wchar_t *const *)args);
    free(args);
    if (status == -1) {
        fwprintf(stderr, L"windres shim: failed to start real windres\n");
        return 1;
    }
    return (int)status;
}
