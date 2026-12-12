#ifndef MW_GAME_GL_PREVIEW_H
#define MW_GAME_GL_PREVIEW_H

#include <OpenGL/OpenGL.h>
#include <OpenGL/gl3.h>
#include <dlfcn.h>
#include <math.h>
#include <stdlib.h>
#include <string.h>

#include "live_pane.h"

typedef struct {
    __typeof__(&glBindFramebuffer) bindFramebuffer;
    __typeof__(&glBindRenderbuffer) bindRenderbuffer;
    __typeof__(&glBlitFramebuffer) blitFramebuffer;
    __typeof__(&glCheckFramebufferStatus) checkFramebufferStatus;
    __typeof__(&glFramebufferRenderbuffer) framebufferRenderbuffer;
    __typeof__(&glGenFramebuffers) genFramebuffers;
    __typeof__(&glGenRenderbuffers) genRenderbuffers;
    __typeof__(&glRenderbufferStorage) renderbufferStorage;
} MWGLFramebufferOps;

typedef struct {
    MWGLFramebufferOps ops;
    GLuint framebuffer;
    GLuint renderbuffer;
    GLsizei width;
    GLsizei height;
    bool doubleBuffered;
    bool checkedProfile;
} MWGLReadback;

static MWGLFramebufferOps mwGLFramebufferOps(CGLContextObj context) {
    GLint profile = 0, screen = 0;
    CGLPixelFormatObj format = CGLGetPixelFormat(context);
    if (!format || CGLGetVirtualScreen(context, &screen) != kCGLNoError ||
        CGLDescribePixelFormat(format, screen, kCGLPFAOpenGLProfile, &profile) != kCGLNoError) {
        return (MWGLFramebufferOps){0};
    }
    if (profile == kCGLOGLPVersion_3_2_Core || profile == kCGLOGLPVersion_GL4_Core) {
        return (MWGLFramebufferOps){
            glBindFramebuffer, glBindRenderbuffer, glBlitFramebuffer, glCheckFramebufferStatus,
            glFramebufferRenderbuffer, glGenFramebuffers, glGenRenderbuffers, glRenderbufferStorage,
        };
    }
    const char *extensions = (const char *)glGetString(GL_EXTENSIONS);
    if (!extensions || !strstr(extensions, "GL_EXT_framebuffer_blit") ||
        !strstr(extensions, "GL_EXT_framebuffer_object")) {
        return (MWGLFramebufferOps){0};
    }
    MWGLFramebufferOps legacy = {
        .bindFramebuffer = dlsym(RTLD_DEFAULT, "glBindFramebufferEXT"),
        .bindRenderbuffer = dlsym(RTLD_DEFAULT, "glBindRenderbufferEXT"),
        .blitFramebuffer = dlsym(RTLD_DEFAULT, "glBlitFramebufferEXT"),
        .checkFramebufferStatus = dlsym(RTLD_DEFAULT, "glCheckFramebufferStatusEXT"),
        .framebufferRenderbuffer = dlsym(RTLD_DEFAULT, "glFramebufferRenderbufferEXT"),
        .genFramebuffers = dlsym(RTLD_DEFAULT, "glGenFramebuffersEXT"),
        .genRenderbuffers = dlsym(RTLD_DEFAULT, "glGenRenderbuffersEXT"),
        .renderbufferStorage = dlsym(RTLD_DEFAULT, "glRenderbufferStorageEXT"),
    };
    if (!legacy.bindFramebuffer || !legacy.bindRenderbuffer || !legacy.blitFramebuffer ||
        !legacy.checkFramebufferStatus || !legacy.framebufferRenderbuffer ||
        !legacy.genFramebuffers || !legacy.genRenderbuffers || !legacy.renderbufferStorage) {
        return (MWGLFramebufferOps){0};
    }
    return legacy;
}

static bool mwGLPrepareScaledReadback(MWGLReadback *readback, GLsizei width, GLsizei height) {
    MWGLFramebufferOps ops = readback->ops;
    if (!readback->framebuffer) {
        ops.genFramebuffers(1, &readback->framebuffer);
    }
    if (!readback->renderbuffer) {
        ops.genRenderbuffers(1, &readback->renderbuffer);
    }
    if (!readback->framebuffer || !readback->renderbuffer) {
        return false;
    }
    ops.bindFramebuffer(GL_DRAW_FRAMEBUFFER, readback->framebuffer);
    if (readback->width != width || readback->height != height) {
        GLint renderbufferBinding = 0;
        glGetIntegerv(GL_RENDERBUFFER_BINDING, &renderbufferBinding);
        ops.bindRenderbuffer(GL_RENDERBUFFER, readback->renderbuffer);
        ops.renderbufferStorage(GL_RENDERBUFFER, GL_RGBA8, width, height);
        ops.framebufferRenderbuffer(GL_DRAW_FRAMEBUFFER, GL_COLOR_ATTACHMENT0,
                                    GL_RENDERBUFFER, readback->renderbuffer);
        ops.bindRenderbuffer(GL_RENDERBUFFER, renderbufferBinding);
        if (ops.checkFramebufferStatus(GL_DRAW_FRAMEBUFFER) != GL_FRAMEBUFFER_COMPLETE) {
            return false;
        }
        readback->width = width;
        readback->height = height;
    }
    return true;
}

static void mwGLReadPackedPixels(GLint x, GLint y, GLsizei width, GLsizei height, void *pixels) {
    const GLenum names[] = {GL_PACK_ALIGNMENT, GL_PACK_ROW_LENGTH, GL_PACK_SKIP_ROWS, GL_PACK_SKIP_PIXELS};
    GLint saved[sizeof(names) / sizeof(*names)], packBuffer = 0;
    glGetIntegerv(GL_PIXEL_PACK_BUFFER_BINDING, &packBuffer);
    glBindBuffer(GL_PIXEL_PACK_BUFFER, 0);
    for (size_t i = 0; i < sizeof(names) / sizeof(*names); i++) {
        glGetIntegerv(names[i], &saved[i]);
        glPixelStorei(names[i], i == 0 ? 1 : 0);
    }
    glReadPixels(x, y, width, height, GL_BGRA, GL_UNSIGNED_BYTE, pixels);
    for (size_t i = 0; i < sizeof(names) / sizeof(*names); i++) {
        glPixelStorei(names[i], saved[i]);
    }
    glBindBuffer(GL_PIXEL_PACK_BUFFER, packBuffer);
}

static bool mwGLPrepareReadback(CGLContextObj context, MWGLReadback *readback) {
    if (!readback->checkedProfile) {
        readback->ops = mwGLFramebufferOps(context);
        GLint screen = 0, doubleBuffered = 1;
        CGLPixelFormatObj format = CGLGetPixelFormat(context);
        if (format && CGLGetVirtualScreen(context, &screen) == kCGLNoError) {
            CGLDescribePixelFormat(format, screen, kCGLPFADoubleBuffer, &doubleBuffered);
        }
        readback->doubleBuffered = doubleBuffered != 0;
        readback->checkedProfile = true;
    }
    return readback->ops.bindFramebuffer != NULL;
}

// Read the game's default back buffer even if it left an FBO bound. Small
// drawables are read directly. Large ones scale before crossing to CPU memory.
static bool mwGLReadFrame(CGLContextObj context, MWGLReadback *readback,
                          size_t maxWidth, size_t maxHeight,
                          uint8_t **pixels, size_t *capacity, size_t *width, size_t *height) {
    if (!mwGLPrepareReadback(context, readback)) {
        return false;
    }
    MWGLFramebufferOps ops = readback->ops;

    GLint source[4] = {0};
    glGetIntegerv(GL_VIEWPORT, source);
    GLint backing[2] = {0};
    if (CGLGetParameter(context, kCGLCPSurfaceBackingSize, backing) == kCGLNoError &&
        backing[0] > 0 && backing[1] > 0) {
        source[0] = source[1] = 0;
        source[2] = backing[0];
        source[3] = backing[1];
    }
    if (source[0] < 0 || source[1] < 0 || source[2] <= 0 || source[3] <= 0 ||
        source[2] > 16384 || source[3] > 16384) {
        return false;
    }
    double scale = fmin(1, fmin((double)maxWidth / source[2], (double)maxHeight / source[3]));
    GLsizei outputWidth = (GLsizei)(source[2] * scale), outputHeight = (GLsizei)(source[3] * scale);
    if (outputWidth <= 0 || outputHeight <= 0) {
        return false;
    }
    size_t bytes = (size_t)outputWidth * outputHeight * 4;
    if (bytes > *capacity) {
        uint8_t *resized = realloc(*pixels, bytes);
        if (!resized) {
            return false;
        }
        *pixels = resized;
        *capacity = bytes;
    }
    memset(*pixels, 0, bytes);
    // An invalid read leaves the destination untouched. Guard both endpoints
    // so an all-black frame remains valid without consuming the game's GL errors.
    const uint32_t firstGuard = 0x76a4d9b3, lastGuard = 0x28e6ac57;
    uint32_t *firstPixel = (uint32_t *)*pixels;
    uint32_t *lastPixel = firstPixel + bytes / sizeof(*firstPixel) - 1;
    *firstPixel = firstGuard;
    if (lastPixel != firstPixel) {
        *lastPixel = lastGuard;
    }

    GLint previousRead = 0, previousDraw = 0, defaultBuffer = 0;
    glGetIntegerv(GL_READ_FRAMEBUFFER_BINDING, &previousRead);
    glGetIntegerv(GL_DRAW_FRAMEBUFFER_BINDING, &previousDraw);
    ops.bindFramebuffer(GL_READ_FRAMEBUFFER, 0);
    glGetIntegerv(GL_READ_BUFFER, &defaultBuffer);
    glReadBuffer(readback->doubleBuffered ? GL_BACK : GL_FRONT);
    bool ready = true;
    if (scale < 1) {
        // A multisampled framebuffer can only be resolved at its native size.
        GLint sampleBuffers = 0;
        ops.bindFramebuffer(GL_DRAW_FRAMEBUFFER, 0);
        glGetIntegerv(GL_SAMPLE_BUFFERS, &sampleBuffers);
        ready = sampleBuffers == 0 && mwGLPrepareScaledReadback(readback, outputWidth, outputHeight);
        if (ready) {
            GLboolean scissor = glIsEnabled(GL_SCISSOR_TEST);
            if (scissor) {
                glDisable(GL_SCISSOR_TEST);
            }
            ops.blitFramebuffer(source[0], source[1], source[0] + source[2], source[1] + source[3],
                0, 0, outputWidth, outputHeight, GL_COLOR_BUFFER_BIT, GL_LINEAR);
            if (scissor) {
                glEnable(GL_SCISSOR_TEST);
            }
            ops.bindFramebuffer(GL_READ_FRAMEBUFFER, readback->framebuffer);
            glReadBuffer(GL_COLOR_ATTACHMENT0);
        }
    }
    if (ready) {
        mwGLReadPackedPixels(scale < 1 ? 0 : source[0], scale < 1 ? 0 : source[1],
                            outputWidth, outputHeight, *pixels);
    }
    ops.bindFramebuffer(GL_READ_FRAMEBUFFER, 0);
    glReadBuffer(defaultBuffer);
    ops.bindFramebuffer(GL_READ_FRAMEBUFFER, previousRead);
    ops.bindFramebuffer(GL_DRAW_FRAMEBUFFER, previousDraw);
    if (!ready || (*firstPixel == firstGuard && (lastPixel == firstPixel || *lastPixel == lastGuard))) {
        return false;
    }
    *width = (size_t)outputWidth;
    *height = (size_t)outputHeight;
    return true;
}

#endif
