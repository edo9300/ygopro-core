/* Freestanding WebAssembly build (wasm32-unknown-unknown, scripts/build-wasm-freestanding.sh) only.
 *
 * Lua is linked against wasi-libc, but the module must run with no WASI host: every WASI system call wasi-libc can reach
 * from Lua is defined here, so the linker resolves it inside the module instead of importing it. There is no file system,
 * clock or console: file operations fail with an errno (Lua's `io` library then returns `nil, message`), clocks read 0.
 * Nothing here is reached by the duel engine itself; only the opt-in `io` library and Lua's seeding touch them. */
#include <errno.h>
#include <stdio.h>
#include <time.h>
#include <wasi/api.h>

/* Not in wasi-libc (ltablib's pivot randomisation, liolib's `io.tmpfile`). */
clock_t clock(void) { return 0; }
FILE *tmpfile(void) {
    errno = ENOTSUP;
    return NULL;
}

/* The WASI imports wasi-libc's `__wasi_*` wrappers call (raw wasip1 signatures). Defining them here makes wasm-ld resolve
 * them inside the module rather than import them from `wasi_snapshot_preview1`. */
#define WASI_STUB(name) __imported_wasi_snapshot_preview1_##name

int32_t WASI_STUB(clock_time_get)(int32_t id, int64_t precision, int32_t time_out) {
    (void)id, (void)precision;
    *(__wasi_timestamp_t *)time_out = 0;
    return __WASI_ERRNO_SUCCESS;
}
int32_t WASI_STUB(fd_close)(int32_t fd) { (void)fd; return __WASI_ERRNO_BADF; }
int32_t WASI_STUB(fd_fdstat_get)(int32_t fd, int32_t stat) { (void)fd, (void)stat; return __WASI_ERRNO_BADF; }
int32_t WASI_STUB(fd_fdstat_set_flags)(int32_t fd, int32_t flags) { (void)fd, (void)flags; return __WASI_ERRNO_BADF; }
/* no preopened directories: enumeration stops at the first descriptor */
int32_t WASI_STUB(fd_prestat_get)(int32_t fd, int32_t out) { (void)fd, (void)out; return __WASI_ERRNO_BADF; }
int32_t WASI_STUB(fd_prestat_dir_name)(int32_t fd, int32_t path, int32_t len) { (void)fd, (void)path, (void)len; return __WASI_ERRNO_BADF; }
int32_t WASI_STUB(fd_read)(int32_t fd, int32_t iovs, int32_t n, int32_t nread) { (void)fd, (void)iovs, (void)n, (void)nread; return __WASI_ERRNO_BADF; }
int32_t WASI_STUB(fd_renumber)(int32_t fd, int32_t to) { (void)fd, (void)to; return __WASI_ERRNO_BADF; }
int32_t WASI_STUB(fd_seek)(int32_t fd, int64_t offset, int32_t whence, int32_t out) { (void)fd, (void)offset, (void)whence, (void)out; return __WASI_ERRNO_BADF; }
/* stdout / stderr (Lua's `print`, `io.write`) go nowhere */
int32_t WASI_STUB(fd_write)(int32_t fd, int32_t iovs, int32_t n, int32_t nwritten) { (void)fd, (void)iovs, (void)n, (void)nwritten; return __WASI_ERRNO_BADF; }
int32_t WASI_STUB(path_open)(int32_t dirfd, int32_t dirflags, int32_t path, int32_t path_len, int32_t oflags, int64_t rights,
                             int64_t rights_inheriting, int32_t fdflags, int32_t fd_out) {
    (void)dirfd, (void)dirflags, (void)path, (void)path_len, (void)oflags, (void)rights, (void)rights_inheriting, (void)fdflags,
        (void)fd_out;
    return __WASI_ERRNO_NOTCAPABLE;
}
_Noreturn void WASI_STUB(proc_exit)(int32_t code) {
    (void)code;
    __builtin_trap();
}
