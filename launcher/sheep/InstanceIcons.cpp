// SPDX-License-Identifier: GPL-3.0-only

#include "InstanceIcons.h"

#include <fcntl.h>
#include <sys/stat.h>
#include <unistd.h>
#include <QBuffer>
#include <QDir>
#include <QFile>
#include <QFileInfo>
#include <QHash>
#include <QImageReader>
#include <QJsonArray>
#include <QScopeGuard>
#include <QSet>
#include <QTemporaryDir>
#include <algorithm>

#include "Application.h"
#include "FileDescriptor.h"
#include "FileSystem.h"
#include "icons/IconList.h"
#include "icons/IconUtils.h"

namespace Sheep {
namespace {

QString tr(const char* text)
{
    return QCoreApplication::translate("InstanceIcons", text);
}

constexpr qint64 g_maxInputBytes = qint64{ 16 } * 1024 * 1024;
constexpr int g_maxImageDimension = 4096;
constexpr int g_iconSize = 512;
constexpr qsizetype g_maxImportCount = 8;

bool validKey(const QString& key)
{
    return !key.isEmpty() && key == key.trimmed() && !key.startsWith('.') && !key.contains('/') && !key.contains('\\') &&
           !key.contains(':') && QFile::encodeName(key).size() <= 240 &&
           std::ranges::none_of(key, [](QChar character) { return character.category() == QChar::Other_Control; });
}

QSet<QString> builtInKeys()
{
    const auto* icons = APPLICATION->icons();
    QSet<QString> reserved{ "default", "ftb_glow", "infinity" };
    for (int row = 0; row < icons->rowCount(); ++row) {
        const auto key = icons->data(icons->index(row), Qt::UserRole).toString();
        const auto* icon = icons->icon(key);
        if (icon && icon->has(IconType::Builtin)) {
            reserved.insert(key.toCaseFolded());
        }
    }
    const QDir bundled(":/sheep/instances");
    for (const auto& file : bundled.entryInfoList(QDir::Files)) {
        reserved.insert(file.completeBaseName().toCaseFolded());
    }
    return reserved;
}

bool regularIcon(const QFileInfo& file)
{
    struct stat info = {};
    return ::lstat(QFile::encodeName(file.absoluteFilePath()).constData(), &info) == 0 && S_ISREG(info.st_mode) && info.st_nlink == 1 &&
           info.st_size > 0 && info.st_size <= g_maxInputBytes;
}

QFileInfoList customFiles(const QDir& directory)
{
    const auto reserved = builtInKeys();
    const auto files = directory.entryInfoList(QDir::Files | QDir::NoSymLinks, QDir::Name | QDir::IgnoreCase);
    QHash<QString, qsizetype> counts;
    for (const auto& file : files) {
        if (IconUtils::isIconSuffix(file.suffix().toLower())) {
            ++counts[file.completeBaseName().toCaseFolded()];
        }
    }
    QFileInfoList available;
    for (const auto& file : files) {
        const auto key = file.completeBaseName();
        const auto folded = key.toCaseFolded();
        if (validKey(key) && !reserved.contains(folded) && counts.value(folded) == 1 && IconUtils::isIconSuffix(file.suffix()) &&
            regularIcon(file)) {
            available.append(file);
        }
    }
    return available;
}

QFileInfo customFile(const QDir& directory, const QString& key)
{
    if (!validKey(key)) {
        return {};
    }
    for (const auto& file : customFiles(directory)) {
        if (file.completeBaseName() == key) {
            return file;
        }
    }
    return {};
}

QImage readIcon(const QFileInfo& source)
{
    const auto fd = openFile(QFile::encodeName(source.absoluteFilePath()).constData(), O_RDONLY | O_NOFOLLOW | O_NONBLOCK | O_CLOEXEC);
    if (fd < 0) {
        return {};
    }
    QFile file;
    if (!file.open(fd, QIODevice::ReadOnly, QFileDevice::AutoCloseHandle)) {
        ::close(fd);
        return {};
    }
    struct stat info = {};
    if (::fstat(fd, &info) != 0 || !S_ISREG(info.st_mode) || info.st_size <= 0 || info.st_size > g_maxInputBytes) {
        return {};
    }
    auto bytes = file.read(g_maxInputBytes + 1);
    if (bytes.isEmpty() || bytes.size() > g_maxInputBytes || file.error() != QFileDevice::NoError) {
        return {};
    }
    QBuffer buffer(&bytes);
    buffer.open(QIODevice::ReadOnly);
    QImageReader reader(&buffer);
    const auto size = reader.size();
    if (size.isEmpty() || size.width() > g_maxImageDimension || size.height() > g_maxImageDimension) {
        return {};
    }
    if (size.width() > g_iconSize || size.height() > g_iconSize) {
        reader.setScaledSize(size.scaled(g_iconSize, g_iconSize, Qt::KeepAspectRatio));
    }
    return reader.read();
}

bool sameFile(int left, int right, const QByteArray& name)
{
    struct stat a = {};
    struct stat b = {};
    return ::fstatat(left, name.constData(), &a, AT_SYMLINK_NOFOLLOW) == 0 &&
           ::fstatat(right, name.constData(), &b, AT_SYMLINK_NOFOLLOW) == 0 && a.st_dev == b.st_dev && a.st_ino == b.st_ino;
}

QStringList importIcons(const QDir& directory, const QJsonValue& input, QString& error)
{
    const auto paths = input.toArray();
    if (paths.isEmpty() || paths.size() > g_maxImportCount) {
        error = tr("Choose one to eight local image files.");
        return {};
    }

    constexpr int directoryFlags = O_RDONLY | O_DIRECTORY | O_NOFOLLOW | O_CLOEXEC;
    const auto destination = openFile(QFile::encodeName(directory.absolutePath()).constData(), directoryFlags);
    if (destination < 0) {
        error = tr("Could not open the icon directory for import.");
        return {};
    }
    const auto closeDestination = qScopeGuard([destination] { ::close(destination); });

    auto used = builtInKeys();
    for (const auto& file : directory.entryInfoList(QDir::AllEntries | QDir::Hidden | QDir::System | QDir::NoDotAndDotDot)) {
        used.insert(file.completeBaseName().toCaseFolded());
    }

    const QTemporaryDir staging(directory.filePath(".sheep-icons-XXXXXX"));
    if (!staging.isValid()) {
        error = tr("Could not prepare the icon directory for import.");
        return {};
    }
    QStringList keys;
    for (const auto& value : paths) {
        const auto path = value.toString();
        const QFileInfo source(path);
        const auto key = source.completeBaseName();
        if (!source.isAbsolute() || path.contains(QChar::Null) || !validKey(key) || !IconUtils::isIconSuffix(source.suffix().toLower())) {
            error = tr("Choose a supported local image with a usable filename.");
            return {};
        }
        if (used.contains(key.toCaseFolded())) {
            error = tr("An icon with this name already exists. Rename the image and retry.");
            return {};
        }
        const auto image = readIcon(source);
        if (image.isNull()) {
            error = tr("Could not read the image. Choose a supported image no larger than 4096 × 4096 pixels and 16 MiB.");
            return {};
        }
        if (!image.save(staging.filePath(key + ".png"), "PNG")) {
            error = tr("Could not write the imported icon.");
            return {};
        }
        used.insert(key.toCaseFolded());
        keys.append(key);
    }

    const auto stageDirectory = openFile(QFile::encodeName(staging.path()).constData(), directoryFlags);
    if (stageDirectory < 0) {
        error = tr("Could not open the prepared icons for import.");
        return {};
    }
    const auto closeStage = qScopeGuard([stageDirectory] { ::close(stageDirectory); });
    QList<QByteArray> installed;
    for (const auto& key : keys) {
        const auto filename = QFile::encodeName(key + ".png");
        // An exclusive hard link publishes a complete PNG without replacing an existing entry.
        if (::linkat(stageDirectory, filename.constData(), destination, filename.constData(), 0) != 0) {
            error = tr("Could not install the icons. An icon may already exist or the directory may be unwritable.");
            for (const auto& name : installed) {
                if (sameFile(stageDirectory, destination, name) && ::unlinkat(destination, name.constData(), 0) != 0) {
                    error = tr("Could not finish importing the icons or undo every file added.");
                }
            }
            return {};
        }
        installed.append(filename);
    }
    return keys;
}

QString instanceIconsDirectory()
{
    const QFileInfo root(QDir::cleanPath(APPLICATION->icons()->getDirectory()));
    return root.isDir() && !root.isSymLink() && root.canonicalFilePath() == root.absoluteFilePath() ? root.absoluteFilePath() : QString();
}

}  // namespace

QJsonArray customInstanceIcons()
{
    const auto path = instanceIconsDirectory();
    if (path.isEmpty()) {
        return {};
    }
    QJsonArray entries;
    for (const auto& file : customFiles(QDir(path))) {
        entries.append(QJsonObject{ { "key", file.completeBaseName() }, { "path", file.absoluteFilePath() } });
    }
    return entries;
}

bool isCustomInstanceIcon(const QString& key)
{
    const auto path = instanceIconsDirectory();
    return !path.isEmpty() && customFile(QDir(path), key).isFile();
}

QJsonObject instanceIcons(const QString& method, const QJsonObject& params, QString& error)
{
    const auto path = instanceIconsDirectory();
    if (path.isEmpty()) {
        error = tr("The configured icon directory is unavailable or uses a symbolic link.");
        return {};
    }
    const QDir directory(path);
    QStringList imported;
    auto* icons = APPLICATION->icons();
    if (method == "instances.icons.import") {
        imported = importIcons(directory, params.value("paths"), error);
        icons->directoryChanged(path);
        if (!error.isEmpty()) {
            return {};
        }
    } else if (method == "instances.icons.remove") {
        const auto key = params.value("icon").toString();
        const auto file = customFile(directory, key);
        if (!file.isFile()) {
            error = tr("Choose an installed custom icon to remove.");
            return {};
        }
        if (!FS::trash(file.absoluteFilePath())) {
            error = tr("Could not move the custom icon to the Trash.");
            return {};
        }
        icons->directoryChanged(path);
    }

    return {
        { "icons", customInstanceIcons() },
        { "firstImported", imported.isEmpty() ? QJsonValue(QJsonValue::Null) : QJsonValue(imported.first()) },
    };
}

}  // namespace Sheep
