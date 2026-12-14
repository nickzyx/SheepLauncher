// SPDX-License-Identifier: GPL-3.0-only
#pragma once

#include <fcntl.h>

namespace Sheep {
// Keep the variadic POSIX call at a single boundary with a typed mode.
inline int openFileAt(int directory, const char* path, int flags, mode_t mode = 0)
{
    return ::openat(directory, path, flags, mode);  // NOLINT(cppcoreguidelines-pro-type-vararg)
}

inline int openFile(const char* path, int flags, mode_t mode = 0)
{
    return openFileAt(AT_FDCWD, path, flags, mode);
}
}  // namespace Sheep
