#ifndef MW_LIVE_PANE_H
#define MW_LIVE_PANE_H

#include <CoreGraphics/CoreGraphics.h>
#include <fcntl.h>
#include <math.h>
#include <stdbool.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>
#include <sys/file.h>
#include <sys/mman.h>
#include <sys/stat.h>
#include <unistd.h>

// Only the selected game and the launcher open this file in the launcher's
// private session directory. Each process keeps just the latest BGRA frame.
#define MW_LIVE_MAX_WIDTH 1920
#define MW_LIVE_MAX_HEIGHT 1200

// The fourth field in the tab selection file controls game activation and placement.
enum {
    MWPaneFocusGame = 0,
    MWPaneBehindPalette = 1,
    MWPaneFocusTabBar = 2,
};

typedef struct {
    pid_t pid;
    unsigned long long revision;
    pid_t previousPID;
    int mode;
} MWTabSelection;

// Split coordinates are normalized to the launcher content area and start at
// its top left. The single-pane header is also understood by older clients.
static inline MWTabSelection mw_read_tab_selection(const char *path,
        void (^readPane)(pid_t, CGRect), bool *split) {
    MWTabSelection selection = {0};
    if (split) *split = false;
    FILE *file = path ? fopen(path, "r") : NULL;
    if (!file) return selection;
    char line[256];
    unsigned int paneCount = 0;
    if (!fgets(line, sizeof(line), file) ||
        sscanf(line, "%d %llu %d %d %u", &selection.pid, &selection.revision,
            &selection.previousPID, &selection.mode, &paneCount) < 3) {
        fclose(file);
        return (MWTabSelection){0};
    }
    if (readPane) {
        if (paneCount == 0 && selection.pid > 0) {
            readPane(selection.pid, CGRectMake(0, 0, 1, 1));
        }
        for (unsigned int index = 0; index < paneCount && fgets(line, sizeof(line), file); index++) {
            pid_t pid;
            double x, y, width, height;
            if (sscanf(line, "%d %lf %lf %lf %lf", &pid, &x, &y, &width, &height) == 5 &&
                pid > 0 && x >= 0 && y >= 0 && width > 0 && height > 0 &&
                x + width <= 1.000001 && y + height <= 1.000001) {
                readPane(pid, CGRectMake(x, y, fmin(width, 1 - x), fmin(height, 1 - y)));
            }
        }
    }
    if (split) *split = paneCount > 0;
    fclose(file);
    return selection;
}

static inline CGRect mw_pane_rect(CGRect area, CGRect pane, bool flipped) {
    // Undo the normalized f32 round trip before AppKit sizes the game. Even a
    // tiny excess can expand its window over the right or bottom pane border.
    double left = round(CGRectGetMinX(pane) * area.size.width);
    double right = round(CGRectGetMaxX(pane) * area.size.width);
    double top = round(CGRectGetMinY(pane) * area.size.height);
    double bottom = round(CGRectGetMaxY(pane) * area.size.height);
    double y = flipped ? CGRectGetMinY(area) + top : CGRectGetMaxY(area) - bottom;
    return CGRectMake(CGRectGetMinX(area) + left, y, fmax(1, right - left), fmax(1, bottom - top));
}

// The phase follows the original geometry fields and is scoped to one
// gesture token and one tab selection (game PID and selection revision).
typedef enum {
    MWLivePaneIdle,
    MWLivePanePrewarm,
    MWLivePaneShown,
    MWLivePaneResume,
} MWLivePanePhase;

typedef struct {
    uint64_t token;
    uint64_t sequence;
    uint32_t width;
    uint32_t height;
    uint8_t pixels[MW_LIVE_MAX_WIDTH * MW_LIVE_MAX_HEIGHT * 4];
} MWLiveFrame;

typedef struct {
    int fd;
    MWLiveFrame *frame;
} MWLiveWriter;

typedef struct {
    int fd;
    const MWLiveFrame *frame;
    uint64_t token;
    uint64_t sequence;
} MWLiveReader;

static inline bool mw_live_writer_open(MWLiveWriter *writer, const char *path) {
    if (writer->frame) return true;
    int fd = open(path, O_RDWR | O_CREAT | O_NOFOLLOW | O_CLOEXEC, 0600);
    if (fd < 0) return false;
    if (flock(fd, LOCK_EX) != 0 || ftruncate(fd, sizeof(MWLiveFrame)) != 0) {
        close(fd);
        return false;
    }
    MWLiveFrame *frame = mmap(NULL, sizeof(*frame), PROT_READ | PROT_WRITE, MAP_SHARED, fd, 0);
    if (frame == MAP_FAILED) {
        close(fd);
        return false;
    }
    frame->sequence = 0;
    flock(fd, LOCK_UN);
    *writer = (MWLiveWriter){.fd = fd, .frame = frame};
    return true;
}

static inline bool mw_live_write_frame(MWLiveWriter *writer, uint64_t token,
        const void *bgra, size_t width, size_t height, size_t bytesPerRow) {
    if (!writer->frame || !bgra || !token || !width || !height ||
        width > MW_LIVE_MAX_WIDTH || height > MW_LIVE_MAX_HEIGHT || bytesPerRow < width * 4) return false;
    if (flock(writer->fd, LOCK_EX) != 0) return false;
    MWLiveFrame *frame = writer->frame;
    size_t rowSize = width * 4;
    if (rowSize == bytesPerRow) {
        memcpy(frame->pixels, bgra, height * rowSize);
    } else {
        for (size_t y = 0; y < height; y++) {
            memcpy(frame->pixels + y * rowSize, (const uint8_t *)bgra + y * bytesPerRow, rowSize);
        }
    }
    frame->token = token;
    frame->width = (uint32_t)width;
    frame->height = (uint32_t)height;
    frame->sequence++;
    flock(writer->fd, LOCK_UN);
    return true;
}

static inline void mw_live_writer_close(MWLiveWriter *writer) {
    if (writer->frame) {
        munmap(writer->frame, sizeof(MWLiveFrame));
        close(writer->fd);
        *writer = (MWLiveWriter){0};
    }
}

static inline bool mw_live_reader_open(MWLiveReader *reader, const char *path) {
    if (reader->frame) return true;
    int fd = open(path, O_RDONLY | O_NOFOLLOW | O_CLOEXEC);
    if (fd < 0) return false;
    struct stat info;
    if (fstat(fd, &info) != 0 || info.st_size != sizeof(MWLiveFrame)) {
        close(fd);
        return false;
    }
    const MWLiveFrame *frame = mmap(NULL, sizeof(*frame), PROT_READ, MAP_SHARED, fd, 0);
    if (frame == MAP_FAILED) {
        close(fd);
        return false;
    }
    *reader = (MWLiveReader){.fd = fd, .frame = frame};
    return true;
}

// Never wait for the capture process on the UI thread. The returned image
// owns its pixels so Core Animation can keep drawing after the next write.
static inline CGImageRef mw_live_read_image(MWLiveReader *reader, uint64_t token) {
    const MWLiveFrame *frame = reader->frame;
    if (!frame || !token || flock(reader->fd, LOCK_SH | LOCK_NB) != 0) return NULL;
    size_t width = frame->width, height = frame->height;
    uint64_t sequence = frame->sequence;
    CFDataRef pixels = NULL;
    if (frame->token == token && sequence && (reader->token != token || reader->sequence != sequence) &&
        width && height && width <= MW_LIVE_MAX_WIDTH && height <= MW_LIVE_MAX_HEIGHT) {
        pixels = CFDataCreate(NULL, frame->pixels, (CFIndex)(width * height * 4));
    }
    flock(reader->fd, LOCK_UN);
    if (!pixels) return NULL;
    CGDataProviderRef provider = CGDataProviderCreateWithCFData(pixels);
    CFRelease(pixels);
    if (!provider) return NULL;
    CGColorSpaceRef color = CGColorSpaceCreateWithName(kCGColorSpaceSRGB);
    CGImageRef image = color ? CGImageCreate(width, height, 8, 32, width * 4, color,
        kCGBitmapByteOrder32Little | kCGImageAlphaPremultipliedFirst, provider, NULL, true,
        kCGRenderingIntentDefault) : NULL;
    if (color) CGColorSpaceRelease(color);
    CGDataProviderRelease(provider);
    if (image) {
        reader->token = token;
        reader->sequence = sequence;
    }
    return image;
}

static inline void mw_live_reader_close(MWLiveReader *reader) {
    if (reader->frame) {
        munmap((void *)reader->frame, sizeof(MWLiveFrame));
        close(reader->fd);
        *reader = (MWLiveReader){0};
    }
}

#endif
