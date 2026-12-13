// SPDX-License-Identifier: GPL-3.0-only
#include "LogFiles.h"

#include <QDir>
#include <QFile>

#include "GZip.h"

namespace LogFiles {

QStringList instanceDirectories()
{
    return { "crash-reports", "logs", QString{} };
}

QStringList nameFilters(bool root)
{
    if (root)
        return { "*.log", "*.log.gz" };
    return { "*.log", "*.log.gz", "*.txt", "*.txt.gz" };
}

bool matchesName(const QString& name, bool root)
{
    return QDir::match(nameFilters(root), name);
}

QString readBlocks(QFile& file, bool compressed, const std::function<bool(const QByteArray&)>& consume)
{
    if (compressed)
        return GZip::readGzFileByBlocks(&file, consume);

    constexpr qint64 blockSize = 64 * 1024;
    while (!file.atEnd()) {
        const auto bytes = file.read(blockSize);
        if (file.error() != QFileDevice::NoError)
            return file.errorString();
        if (bytes.isEmpty() || !consume(bytes))
            break;
    }
    return {};
}

}
