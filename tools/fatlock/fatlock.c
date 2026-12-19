// The file locking of FatFs (`FF_FS_LOCK`, `CONFIG_FATFS_FS_LOCK` in the firmware) on the PC:
// a library preloaded into the simulator and the test binaries (`run.sh`) that refuses, with
// EACCES as the FAT VFS of ESP-IDF 5.5 maps FR_LOCKED (`fresult_to_errno` in vfs_fat.c; Rust's
// `ErrorKind::PermissionDenied`):
// - opening a file for reading while it is open for writing,
// - opening a file for writing while it is open at all,
// - deleting or renaming a file or a folder that is open (a folder is open while it is read).
// Files are told apart by device and inode; only regular files and folders count. Every refusal
// is reported on stderr as a line starting with `fatlock:` (with a backtrace when
// PAPERUST_FATLOCK_TRACE=1), and appended to the file named by PAPERUST_FATLOCK_LOG if set. PAPERUST_FATLOCK=0 turns the rules off. The limit on objects open
// at once (16 in the firmware) is not emulated.
#define _GNU_SOURCE
#include <dirent.h>
#include <execinfo.h>
#include <errno.h>
#include <fcntl.h>
#include <pthread.h>
#include <stdarg.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <unistd.h>
#ifndef __APPLE__
#include <dlfcn.h>
#endif

#define SLOTS 4096

struct slot {
    int used;
    dev_t dev;
    ino_t ino;
    int readers;
    int writer;
};

struct handle {
    int fd; // -1: a folder read through `dir`
    DIR *dir;
    dev_t dev;
    ino_t ino;
    int write;
};

static pthread_mutex_t lock = PTHREAD_MUTEX_INITIALIZER;
static struct slot slots[SLOTS];
static struct handle handles[SLOTS];
static int handle_count;

static int enabled(void) {
    const char *value = getenv("PAPERUST_FATLOCK");
    return !(value && strcmp(value, "0") == 0);
}

static void report(const char *what, const char *path) {
    char line[1200];
    int n = snprintf(line, sizeof line, "fatlock: %s refused (FR_LOCKED): %s\n", what, path ? path : "?");
    if (n < 0) {
        return;
    }
    if ((size_t)n > sizeof line) {
        n = sizeof line;
    }
    if (write(2, line, (size_t)n) < 0) {
    }
    const char *trace = getenv("PAPERUST_FATLOCK_TRACE");
    if (trace && strcmp(trace, "1") == 0) {
        void *frames[64];
        backtrace_symbols_fd(frames, backtrace(frames, 64), 2);
    }
    const char *log = getenv("PAPERUST_FATLOCK_LOG");
    if (log) {
        FILE *out = fopen(log, "a");
        if (out) {
            fputs(line, out);
            fclose(out);
        }
    }
}

static struct slot *find(dev_t dev, ino_t ino) {
    for (int i = 0; i < SLOTS; i++) {
        if (slots[i].used && slots[i].dev == dev && slots[i].ino == ino) {
            return &slots[i];
        }
    }
    return NULL;
}

static struct slot *find_or_add(dev_t dev, ino_t ino) {
    struct slot *slot = find(dev, ino);
    if (slot) {
        return slot;
    }
    for (int i = 0; i < SLOTS; i++) {
        if (!slots[i].used) {
            slots[i] = (struct slot){1, dev, ino, 0, 0};
            return &slots[i];
        }
    }
    return NULL;
}

static int counted(mode_t mode) {
    return S_ISREG(mode) || S_ISDIR(mode);
}

// Why `st` may not be opened with `write`, NULL if it may.
static const char *refusal(const struct stat *st, int write) {
    struct slot *slot = find(st->st_dev, st->st_ino);
    if (!slot || (!slot->writer && !write) || (!slot->writer && slot->readers == 0)) {
        return NULL;
    }
    return write ? "opening for writing a file that is open" : "opening a file that is open for writing";
}

static void remember(int fd, DIR *dir, const struct stat *st, int write) {
    struct slot *slot = find_or_add(st->st_dev, st->st_ino);
    if (!slot || handle_count >= SLOTS) {
        return;
    }
    if (write) {
        slot->writer = 1;
    } else {
        slot->readers++;
    }
    handles[handle_count++] = (struct handle){fd, dir, st->st_dev, st->st_ino, write};
}

static void forget(int fd, DIR *dir) {
    for (int i = 0; i < handle_count; i++) {
        if ((dir && handles[i].dir == dir) || (!dir && handles[i].fd == fd && !handles[i].dir)) {
            struct slot *slot = find(handles[i].dev, handles[i].ino);
            if (slot) {
                if (handles[i].write) {
                    slot->writer = 0;
                } else {
                    slot->readers--;
                }
                if (!slot->writer && slot->readers <= 0) {
                    slot->used = 0;
                }
            }
            handles[i] = handles[--handle_count];
            return;
        }
    }
}

// Whether the object at `path` (relative to `dirfd`) is open; reported if so.
static int is_open(int dirfd, const char *path, const char *what) {
    struct stat st;
    if (fstatat(dirfd, path, &st, AT_SYMLINK_NOFOLLOW) != 0 || !counted(st.st_mode)) {
        return 0;
    }
    pthread_mutex_lock(&lock);
    int open = find(st.st_dev, st.st_ino) != NULL;
    pthread_mutex_unlock(&lock);
    if (open) {
        report(what, path);
    }
    return open;
}

#ifdef __APPLE__
#define REAL(name) name
#else
#define REAL(name) real_##name
static int (*real_openat)(int, const char *, int, ...);
static int (*real_close)(int);
static DIR *(*real_opendir)(const char *);
static DIR *(*real_fdopendir)(int);
static int (*real_closedir)(DIR *);
static int (*real_unlink)(const char *);
static int (*real_unlinkat)(int, const char *, int);
static int (*real_rmdir)(const char *);
static int (*real_rename)(const char *, const char *);
static int (*real_renameat)(int, const char *, int, const char *);
static void init(void) {
    real_openat = dlsym(RTLD_NEXT, "openat");
    real_close = dlsym(RTLD_NEXT, "close");
    real_opendir = dlsym(RTLD_NEXT, "opendir");
    real_fdopendir = dlsym(RTLD_NEXT, "fdopendir");
    real_closedir = dlsym(RTLD_NEXT, "closedir");
    real_unlink = dlsym(RTLD_NEXT, "unlink");
    real_unlinkat = dlsym(RTLD_NEXT, "unlinkat");
    real_rmdir = dlsym(RTLD_NEXT, "rmdir");
    real_rename = dlsym(RTLD_NEXT, "rename");
    real_renameat = dlsym(RTLD_NEXT, "renameat");
}
// Another library may open files before this one's constructors ran.
#define ENSURE()        \
    if (!real_renameat) \
    init()
#endif
#ifdef __APPLE__
#define ENSURE()
#endif

static int locked_openat(int dirfd, const char *path, int flags, mode_t mode) {
    ENSURE();
    if (!enabled()) {
        return REAL(openat)(dirfd, path, flags, mode);
    }
    int write = (flags & O_ACCMODE) != O_RDONLY || (flags & O_TRUNC);
    pthread_mutex_lock(&lock);
    struct stat before;
    const char *refused = NULL;
    if (fstatat(dirfd, path, &before, 0) == 0 && counted(before.st_mode)) {
        refused = refusal(&before, write);
    }
    if (refused) {
        pthread_mutex_unlock(&lock);
        report(refused, path);
        errno = EACCES;
        return -1;
    }
    int fd = REAL(openat)(dirfd, path, flags, mode);
    struct stat st;
    if (fd >= 0 && fstat(fd, &st) == 0 && counted(st.st_mode)) {
        remember(fd, NULL, &st, write);
    }
    pthread_mutex_unlock(&lock);
    return fd;
}

static int mode_of(int flags, va_list args) {
    return (flags & O_CREAT) ? va_arg(args, int) : 0;
}

int fatlock_open(const char *path, int flags, ...) {
    va_list args;
    va_start(args, flags);
    mode_t mode = (mode_t)mode_of(flags, args);
    va_end(args);
    return locked_openat(AT_FDCWD, path, flags, mode);
}

int fatlock_openat(int dirfd, const char *path, int flags, ...) {
    va_list args;
    va_start(args, flags);
    mode_t mode = (mode_t)mode_of(flags, args);
    va_end(args);
    return locked_openat(dirfd, path, flags, mode);
}

int fatlock_close(int fd) {
    ENSURE();
    pthread_mutex_lock(&lock);
    forget(fd, NULL);
    pthread_mutex_unlock(&lock);
    return REAL(close)(fd);
}

DIR *fatlock_opendir(const char *path) {
    ENSURE();
    DIR *dir = REAL(opendir)(path);
    struct stat st;
    if (dir && enabled() && fstat(dirfd(dir), &st) == 0) {
        pthread_mutex_lock(&lock);
        remember(-1, dir, &st, 0);
        pthread_mutex_unlock(&lock);
    }
    return dir;
}

DIR *fatlock_fdopendir(int fd) {
    ENSURE();
    DIR *dir = REAL(fdopendir)(fd);
    if (dir) {
        // The descriptor now belongs to the folder handle: counted once, as a folder.
        pthread_mutex_lock(&lock);
        forget(fd, NULL);
        struct stat st;
        if (enabled() && fstat(fd, &st) == 0) {
            remember(-1, dir, &st, 0);
        }
        pthread_mutex_unlock(&lock);
    }
    return dir;
}

int fatlock_closedir(DIR *dir) {
    ENSURE();
    pthread_mutex_lock(&lock);
    forget(-1, dir);
    pthread_mutex_unlock(&lock);
    return REAL(closedir)(dir);
}

int fatlock_unlink(const char *path) {
    ENSURE();
    if (enabled() && is_open(AT_FDCWD, path, "deleting an open file")) {
        errno = EACCES;
        return -1;
    }
    return REAL(unlink)(path);
}

int fatlock_unlinkat(int dirfd, const char *path, int flags) {
    ENSURE();
    if (enabled() && is_open(dirfd, path, "deleting an open file or folder")) {
        errno = EACCES;
        return -1;
    }
    return REAL(unlinkat)(dirfd, path, flags);
}

int fatlock_rmdir(const char *path) {
    ENSURE();
    if (enabled() && is_open(AT_FDCWD, path, "deleting an open folder")) {
        errno = EACCES;
        return -1;
    }
    return REAL(rmdir)(path);
}

int fatlock_rename(const char *from, const char *to) {
    ENSURE();
    if (enabled() && is_open(AT_FDCWD, from, "renaming an open file or folder")) {
        errno = EACCES;
        return -1;
    }
    return REAL(rename)(from, to);
}

int fatlock_renameat(int fromfd, const char *from, int tofd, const char *to) {
    ENSURE();
    if (enabled() && is_open(fromfd, from, "renaming an open file or folder")) {
        errno = EACCES;
        return -1;
    }
    return REAL(renameat)(fromfd, from, tofd, to);
}

#ifdef __APPLE__
// dyld's interposing: calls to the right-hand functions from every other image go to ours.
#define INTERPOSE(ours, theirs)                                                                  \
    __attribute__((used)) static const struct {                                                  \
        const void *replacement;                                                                 \
        const void *replacee;                                                                    \
    } interpose_##theirs __attribute__((section("__DATA,__interpose"))) = {(const void *)ours,   \
                                                                            (const void *)theirs};
INTERPOSE(fatlock_open, open)
INTERPOSE(fatlock_openat, openat)
INTERPOSE(fatlock_close, close)
INTERPOSE(fatlock_opendir, opendir)
INTERPOSE(fatlock_fdopendir, fdopendir)
INTERPOSE(fatlock_closedir, closedir)
INTERPOSE(fatlock_unlink, unlink)
INTERPOSE(fatlock_unlinkat, unlinkat)
INTERPOSE(fatlock_rmdir, rmdir)
INTERPOSE(fatlock_rename, rename)
INTERPOSE(fatlock_renameat, renameat)
#else
// The names glibc's callers link against, Rust's std included (open64 and openat64).
int open(const char *path, int flags, ...) __attribute__((alias("fatlock_open")));
int open64(const char *path, int flags, ...) __attribute__((alias("fatlock_open")));
int openat(int dirfd, const char *path, int flags, ...) __attribute__((alias("fatlock_openat")));
int openat64(int dirfd, const char *path, int flags, ...) __attribute__((alias("fatlock_openat")));
int close(int fd) __attribute__((alias("fatlock_close")));
DIR *opendir(const char *path) __attribute__((alias("fatlock_opendir")));
DIR *fdopendir(int fd) __attribute__((alias("fatlock_fdopendir")));
int closedir(DIR *dir) __attribute__((alias("fatlock_closedir")));
int unlink(const char *path) __attribute__((alias("fatlock_unlink")));
int unlinkat(int dirfd, const char *path, int flags) __attribute__((alias("fatlock_unlinkat")));
int rmdir(const char *path) __attribute__((alias("fatlock_rmdir")));
int rename(const char *from, const char *to) __attribute__((alias("fatlock_rename")));
int renameat(int fromfd, const char *from, int tofd, const char *to) __attribute__((alias("fatlock_renameat")));
#endif
