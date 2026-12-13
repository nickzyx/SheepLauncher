#pragma once

#include <QDateTime>
#include <QDir>
#include <QFileInfo>
#include <QString>
#include <memory>

struct ScreenShot {
    using Ptr = std::shared_ptr<ScreenShot>;

    static QStringList nameFilters(bool includeJpeg = false)
    {
        if (includeJpeg)
            return { "*.png", "*.jpg", "*.jpeg" };
        return { "*.png" };
    }

    static bool acceptsFilename(const QString& name, bool includeJpeg = false)
    {
        return !name.startsWith('.') && !name.contains('/') && !name.contains('\\') &&
               QDir::match(nameFilters(includeJpeg), name);
    }

    ScreenShot(QFileInfo file) { m_file = file; }
    QFileInfo m_file;
    QString m_url;
    QString m_imgurId;
    QString m_imgurDeleteHash;
};
