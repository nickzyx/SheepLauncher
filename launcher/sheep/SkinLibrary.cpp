// SPDX-License-Identifier: GPL-3.0-only
#include "SkinLibrary.h"

#include <QBuffer>
#include <QCoreApplication>
#include <QDir>
#include <QFile>
#include <QJsonArray>
#include <QJsonDocument>
#include <QUuid>

#include <fcntl.h>
#include <sys/stat.h>
#include <unistd.h>
#include <cerrno>
#include <utility>

#include "Application.h"
#include "FileDescriptor.h"
#include "minecraft/skins/SkinList.h"
#include "settings/SettingsObject.h"

namespace Sheep {
namespace {

constexpr int g_directoryFlags = O_RDONLY | O_DIRECTORY | O_NOFOLLOW | O_CLOEXEC;
constexpr int g_readFlags = O_RDONLY | O_NOFOLLOW | O_NONBLOCK | O_CLOEXEC;
constexpr int g_createFlags = O_WRONLY | O_CREAT | O_EXCL | O_NOFOLLOW | O_CLOEXEC;
constexpr qsizetype g_maxIndexBytes = qsizetype{ 1024 } * 1024;
constexpr qsizetype g_pageSize = 24;

QString tr(const char* message)
{
    return QCoreApplication::translate("SkinLibrary", message);
}

class Descriptor {
   public:
    explicit Descriptor(int fd = -1) : m_fd(fd) {}
    ~Descriptor() { reset(-1); }
    Descriptor(const Descriptor&) = delete;
    Descriptor& operator=(const Descriptor&) = delete;
    Descriptor(Descriptor&& other) noexcept : m_fd(std::exchange(other.m_fd, -1)) {}
    int get() const { return m_fd; }
    explicit operator bool() const { return m_fd != -1; }
    void reset(int fd)
    {
        if (m_fd != -1) {
            ::close(m_fd);
        }
        m_fd = fd;
    }

   private:
    int m_fd;
};

QString absolutePath(QString path)
{
    if (!QDir::isAbsolutePath(path) || path.contains(QChar::Null) || path.split('/').contains("..")) {
        return {};
    }
    path = QDir::cleanPath(path);
#ifdef Q_OS_MACOS
    if (path.startsWith("/tmp/") || path == "/tmp" || path.startsWith("/var/") || path == "/var") {
        path.prepend("/private");
    }
#endif
    return path;
}

Descriptor openDirectory(const QString& path, bool create = false)
{
    if (path.isEmpty()) {
        return Descriptor();
    }
    Descriptor directory(openFile("/", g_directoryFlags));
    for (const auto& part : path.split('/', Qt::SkipEmptyParts)) {
        const auto name = QFile::encodeName(part);
        int child = openFileAt(directory.get(), name.constData(), g_directoryFlags);
        if (child == -1 && errno == ENOENT && create) {
            if (::mkdirat(directory.get(), name.constData(), 0700) == 0 || errno == EEXIST) {
                child = openFileAt(directory.get(), name.constData(), g_directoryFlags);
            }
        }
        directory.reset(child);
        if (!directory) {
            break;
        }
    }
    return directory;
}

QString skinName(const QString& filename)
{
    const QFileInfo info(filename);
    auto name = info.completeBaseName();
    if (info.fileName() != filename || info.suffix().compare("png", Qt::CaseInsensitive) != 0 || name.trimmed().isEmpty() ||
        name.toUtf8().size() > 200 || name.contains('\\') || name.contains(':')) {
        return {};
    }
    for (const auto character : name) {
        if (character.category() == QChar::Other_Control) {
            return {};
        }
    }
    return name;
}

Descriptor openRegular(int directory, const QString& filename)
{
    Descriptor file(openFileAt(directory, QFile::encodeName(filename).constData(), g_readFlags));
    struct stat info = {};
    if (!file || ::fstat(file.get(), &info) != 0 || !S_ISREG(info.st_mode) || info.st_nlink != 1) {
        return Descriptor();
    }
    return file;
}

QByteArray readSkin(int directory, const QString& filename)
{
    const auto descriptor = openRegular(directory, filename);
    QFile file;
    return descriptor && file.open(descriptor.get(), QIODevice::ReadOnly) ? SkinList::readSkinPng(file) : QByteArray();
}

QHash<QString, QString> modelIndex(int directory)
{
    const auto descriptor = openRegular(directory, "index.json");
    QFile file;
    if (!descriptor || !file.open(descriptor.get(), QIODevice::ReadOnly)) {
        return {};
    }
    const auto bytes = file.read(g_maxIndexBytes + 1);
    if (bytes.size() > g_maxIndexBytes) {
        return {};
    }
    QHash<QString, QString> models;
    const auto entries = QJsonDocument::fromJson(bytes).object().value("skins").toArray();
    for (const auto& entry : entries) {
        const auto skin = entry.toObject();
        const auto model = skin.value("model").toString();
        if (model == "SLIM" || model == "CLASSIC") {
            models.insert(skin.value("name").toString(), model);
        }
    }
    return models;
}

QJsonObject skinItem(const QString& filename, const QByteArray& png, const QHash<QString, QString>& models)
{
    const auto name = skinName(filename);
    const auto model = models.value(name, SkinList::inferredModel(filename) == SkinModel::SLIM ? "SLIM" : "CLASSIC");
    return { { "name", name }, { "model", model }, { "png", QString::fromLatin1(png.toBase64()) } };
}

bool publishSkin(int directory, const QString& filename, const QByteArray& png)
{
    const auto temporary = ".sheep-skin-" + QUuid::createUuid().toByteArray(QUuid::Id128);
    const Descriptor descriptor(openFileAt(directory, temporary.constData(), g_createFlags, 0600));
    if (!descriptor) {
        return false;
    }
    QFile file;
    const auto destination = QFile::encodeName(filename);
    const bool published = file.open(descriptor.get(), QIODevice::WriteOnly) && file.write(png) == png.size() && file.flush() &&
                           ::linkat(directory, temporary.constData(), directory, destination.constData(), 0) == 0;
    ::unlinkat(directory, temporary.constData(), 0);
    return published;
}

QJsonObject exportSkin(const QJsonObject& params, QString& error)
{
    const QFileInfo selection(absolutePath(params.value("path").toString()));
    if (skinName(selection.fileName()).isEmpty()) {
        error = tr("Choose a destination ending in .png.");
        return {};
    }
    const auto decoded = QByteArray::fromBase64Encoding(params.value("png").toString().toLatin1(), QByteArray::AbortOnBase64DecodingErrors);
    QBuffer source;
    if (!decoded) {
        error = tr("Could not read the selected skin.");
        return {};
    }
    source.setData(decoded.decoded);
    source.open(QIODevice::ReadOnly);
    const auto png = SkinList::readSkinPng(source);
    const auto parent = openDirectory(selection.absolutePath());
    if (png.isEmpty() || !parent || !publishSkin(parent.get(), selection.fileName(), png)) {
        error = tr("Could not save the skin. Choose a writable folder and a new filename.");
    }
    return {};
}

}  // namespace

QJsonObject skinLibrary(const QString& method, const QJsonObject& params, QString& error)
{
    if (method == "skins.export") {
        return exportSkin(params, error);
    }

    const auto directory = absolutePath(QDir(APPLICATION->settings()->get("SkinsDir").toString()).absolutePath());
    const auto parent = openDirectory(directory, true);
    if (!parent) {
        error = tr("Could not open the skins folder without following links.");
        return {};
    }

    const auto models = modelIndex(parent.get());
    if (method == "skins.list") {
        const auto after = params.value("after").toString();
        QJsonArray items;
        QString next;
        for (const auto& filename : SkinList::skinFiles(QDir(directory))) {
            if ((!after.isEmpty() && filename <= after) || skinName(filename).isEmpty()) {
                continue;
            }
            const auto png = readSkin(parent.get(), filename);
            if (png.isEmpty()) {
                continue;
            }
            items.append(skinItem(filename, png, models));
            if (items.size() == g_pageSize) {
                next = filename;
                break;
            }
        }
        return { { "directory", directory }, { "items", items }, { "next", next } };
    }

    const QFileInfo selection(absolutePath(params.value("path").toString()));
    const auto name = skinName(selection.fileName());
    const auto source = openDirectory(selection.absolutePath());
    if (name.isEmpty() || !source) {
        error = tr("Choose a readable PNG skin file.");
        return {};
    }
    const auto png = readSkin(source.get(), selection.fileName());
    if (png.isEmpty()) {
        error = tr("Choose a 64 × 64 or 64 × 32 Minecraft PNG skin.");
        return {};
    }

    const auto filename = name + ".png";
    if (readSkin(parent.get(), filename) != png && !publishSkin(parent.get(), filename, png)) {
        error = tr("Could not import the skin. A file with this name may already exist.");
        return {};
    }
    return skinItem(filename, png, models);
}

}  // namespace Sheep
