// SPDX-License-Identifier: GPL-3.0-only
#include "InstanceContent.h"
#include "FileDescriptor.h"

#include <QBuffer>
#include <QImageReader>

#include <dirent.h>
#include <fcntl.h>
#include <sys/stat.h>
#include <tag_list.h>
#include <unistd.h>
#include <QCoreApplication>
#include <QCryptographicHash>
#include <QDir>
#include <QFile>
#include <QFileInfo>
#include <QJsonArray>
#include <QJsonDocument>
#include <QProcess>
#include <QSet>
#include <QSortFilterProxyModel>
#include <QTemporaryDir>
#include <QUuid>
#include <algorithm>
#include <array>
#include <cstdio>

#include <cerrno>
#include <functional>
#include <iterator>
#include <memory>
#include <optional>
#include <ranges>
#include <utility>
#include <vector>

#include "Application.h"
#include "Commandline.h"
#include "FileSystem.h"
#include "GZip.h"
#include "InstanceList.h"
#include "Json.h"
#include "Version.h"
#include "archive/ArchiveReader.h"
#include "archive/ArchiveWriter.h"
#include "launch/LogFiles.h"
#include "minecraft/MinecraftInstance.h"
#include "minecraft/PackProfile.h"
#include "minecraft/ServerList.h"
#include "minecraft/World.h"
#include "minecraft/launch/MinecraftTarget.h"
#include "minecraft/mod/DataPack.h"
#include "minecraft/mod/MetadataHandler.h"
#include "minecraft/mod/ModFolderModel.h"
#include "minecraft/mod/ResourceFolderModel.h"
#include "minecraft/mod/tasks/LocalDataPackParseTask.h"
#include "minecraft/mod/tasks/LocalModParseTask.h"
#include "minecraft/mod/tasks/LocalResourceParse.h"
#include "minecraft/mod/tasks/LocalTexturePackParseTask.h"
#include "modplatform/ResourceType.h"
#include "modplatform/helpers/ExportToModList.h"
#include "modplatform/modrinth/ModrinthPackIndex.h"
#include "modplatform/packwiz/Packwiz.h"
#include "screenshots/Screenshot.h"
#include "settings/INISettingsObject.h"
#include "settings/Setting.h"
#include "settings/SettingsObject.h"
#include "tasks/ConcurrentTask.h"
#include "ui/pages/instance/ServerPingTask.h"

namespace Sheep {
namespace {

constexpr int g_directoryFlags = O_RDONLY | O_DIRECTORY | O_CLOEXEC | O_NOFOLLOW;
constexpr int g_readFlags = O_RDONLY | O_CLOEXEC | O_NOFOLLOW | O_NONBLOCK;
constexpr int g_newFileFlags = O_WRONLY | O_CREAT | O_EXCL | O_CLOEXEC | O_NOFOLLOW;
constexpr auto g_disabledSuffix = ".disabled";
constexpr qsizetype g_maxLogBytes = 512LL * 1024;
constexpr qsizetype g_maxNbtBytes = 16LL * 1024 * 1024;
constexpr int g_maxBatch = 64;
constexpr qsizetype g_maxServerIconBytes = 24LL * 1024;
constexpr int g_maxDirectoryDepth = 64;
constexpr qsizetype g_maxArchiveEntries = 100'000;
constexpr qint64 g_maxExpandedWorldBytes = 16LL * 1024 * 1024 * 1024;

QString tr(const char* text)
{
    return QCoreApplication::translate("InstanceContent", text);
}

QString serverIcon(const QByteArray& bytes)
{
    if (bytes.isEmpty() || bytes.size() > g_maxServerIconBytes) {
        return {};
    }
    QBuffer buffer;
    buffer.setData(bytes);
    if (!buffer.open(QIODevice::ReadOnly)) {
        return {};
    }
    QImageReader image(&buffer, "png");
    if (image.size() != QSize(64, 64) || image.read().isNull()) {
        return {};
    }
    return QString::fromLatin1(bytes.toBase64());
}

class Descriptor {
   public:
    Descriptor() = default;
    explicit Descriptor(int value) : m_value(value) {}
    Descriptor(const Descriptor&) = delete;
    Descriptor& operator=(const Descriptor&) = delete;
    Descriptor(Descriptor&& other) noexcept : m_value(other.release()) {}
    Descriptor& operator=(Descriptor&& other) noexcept
    {
        if (this != &other) {
            close();
            m_value = other.release();
        }
        return *this;
    }
    ~Descriptor() { close(); }
    int get() const { return m_value; }
    explicit operator bool() const { return m_value != -1; }
    int release() { return std::exchange(m_value, -1); }

   private:
    void close() const
    {
        if (m_value != -1) {
            ::close(m_value);
        }
    }
    int m_value = -1;
};

struct Folder {
    QString path;
    Descriptor descriptor;
    int fd() const { return descriptor.get(); }
};

bool validName(const QString& name)
{
    return !name.isEmpty() && name != "." && name != ".." && QFile::encodeName(name).size() <= 255 && !name.contains('/') &&
           !name.contains('\\') && std::ranges::none_of(name, [](QChar c) { return c.category() == QChar::Other_Control; });
}

QString absolutePickerPath(const QString& path)
{
    if (!QDir::isAbsolutePath(path) || path.contains(QChar::Null) || path.split('/').contains("..")) {
        return {};
    }
    auto normal = QDir::cleanPath(path);
#ifdef Q_OS_MACOS
    if (normal.startsWith("/tmp/") || normal.startsWith("/var/")) {
        normal.prepend("/private");
    }
#endif
    return normal;
}

// Walk from a trusted descriptor. A missing path can be listed as empty, but
// a symlink or a file at a directory location always makes the request fail.
Folder openFolders(Folder folder, const QStringList& names, bool create, QString& error)
{
    for (const auto& name : names) {
        if (!validName(name)) {
            error = tr("Invalid content folder.");
            return {};
        }
        const auto encoded = QFile::encodeName(name);
        if (folder.descriptor) {
            int next = openFileAt(folder.fd(), encoded.constData(), g_directoryFlags);
            if (next == -1 && errno == ENOENT && create) {
                if (::mkdirat(folder.fd(), encoded.constData(), 0700) == 0 || errno == EEXIST) {
                    next = openFileAt(folder.fd(), encoded.constData(), g_directoryFlags);
                }
            }
            if (next == -1 && (create || errno != ENOENT)) {
                error = tr("Could not open a content folder without following links.");
                return {};
            }
            folder.descriptor = Descriptor(next);
        }
        folder.path = QDir(folder.path).filePath(name);
    }
    return folder;
}

Folder openAbsolute(const QString& path, QString& error)
{
    return openFolders({ .path = "/", .descriptor = Descriptor(openFile("/", g_directoryFlags)) }, path.split('/', Qt::SkipEmptyParts),
                       false, error);
}

Folder childFolder(const Folder& parent, const QStringList& names, bool create, QString& error)
{
    Descriptor duplicate(parent.descriptor ? ::fcntl(parent.fd(), F_DUPFD_CLOEXEC, 0) : -1);
    if (parent.descriptor && !duplicate) {
        error = tr("Could not open a content folder.");
        return {};
    }
    return openFolders({ .path = parent.path, .descriptor = std::move(duplicate) }, names, create, error);
}

std::optional<struct stat> fileInfo(int folder, const QString& name)
{
    if (folder == -1 || !validName(name)) {
        return std::nullopt;
    }
    struct stat info = {};
    if (::fstatat(folder, QFile::encodeName(name).constData(), &info, AT_SYMLINK_NOFOLLOW) != 0) {
        return std::nullopt;
    }
    return info;
}

bool isRegular(const struct stat& info)
{
    return S_ISREG(info.st_mode) && info.st_nlink == 1;
}

QString fileRevision(const struct stat& info)
{
#ifdef Q_OS_MACOS
    const auto modified = info.st_mtimespec;
    const auto changed = info.st_ctimespec;
#else
    const auto modified = info.st_mtim;
    const auto changed = info.st_ctim;
#endif
    return QString("%1:%2:%3:%4:%5:%6:%7")
        .arg(info.st_dev)
        .arg(info.st_ino)
        .arg(info.st_size)
        .arg(modified.tv_sec)
        .arg(modified.tv_nsec)
        .arg(changed.tv_sec)
        .arg(changed.tv_nsec);
}

Descriptor openRegular(int folder, const QString& name)
{
    if (folder == -1 || !validName(name)) {
        return {};
    }
    Descriptor file(openFileAt(folder, QFile::encodeName(name).constData(), g_readFlags));
    struct stat info = {};
    if (!file || ::fstat(file.get(), &info) != 0 || !isRegular(info)) {
        return {};
    }
    return file;
}

QStringList directoryNames(const Folder& folder, bool& ok)
{
    QStringList names;
    ok = true;
    if (!folder.descriptor) {
        return names;
    }
    Descriptor scan(openFileAt(folder.fd(), ".", g_directoryFlags));
    const std::unique_ptr<DIR, decltype(&::closedir)> directory(scan ? ::fdopendir(scan.get()) : nullptr, ::closedir);
    if (!directory) {
        ok = false;
        return names;
    }
    scan.release();
    for (;;) {
        errno = 0;
        const auto* entry = ::readdir(directory.get());
        if (!entry) {
            ok = errno == 0;
            break;
        }
        const auto name = QFile::decodeName(std::data(entry->d_name));
        if (name != "." && name != "..") {
            names.append(name);
        }
    }
    return names;
}

bool moveNew(int source, const QString& from, int destination, const QString& to)
{
    const auto fromName = QFile::encodeName(from);
    const auto toName = QFile::encodeName(to);
#ifdef Q_OS_MACOS
    return ::renameatx_np(source, fromName.constData(), destination, toName.constData(), RENAME_EXCL) == 0;
#else
    // The instance lock serializes launcher edits. An existing destination is never overwritten.
    return source >= 0 && destination >= 0 && !fileInfo(destination, to) &&
           ::renameat(source, fromName.constData(), destination, toName.constData()) == 0;
#endif
}

bool writeNew(int destination, const QString& name, const QByteArray& bytes)
{
    const Descriptor descriptor(openFileAt(destination, QFile::encodeName(name).constData(), g_newFileFlags, 0600));
    QFile out;
    return descriptor && out.open(descriptor.get(), QIODevice::WriteOnly) && out.write(bytes) == bytes.size() && out.flush();
}

bool writeAtomically(const Folder& folder, const QString& name, const QByteArray& bytes)
{
    const auto temporary = ".sheep-content-" + QUuid::createUuid().toString(QUuid::Id128);
    if (writeNew(folder.fd(), temporary, bytes) &&
        ::renameat(folder.fd(), QFile::encodeName(temporary).constData(), folder.fd(), QFile::encodeName(name).constData()) == 0) {
        return true;
    }
    ::unlinkat(folder.fd(), QFile::encodeName(temporary).constData(), 0);
    return false;
}

QByteArray readBounded(Descriptor descriptor, bool gzip, qsizetype limit, bool& ok, bool& truncated)
{
    QByteArray data;
    ok = false;
    truncated = false;
    QFile file;
    if (!descriptor || !file.open(descriptor.get(), QIODevice::ReadOnly)) {
        return data;
    }
    if (gzip) {
        ok = GZip::readGzFileByBlocks(&file, [&](const QByteArray& block) {
                 const auto available = limit - data.size();
                 data.append(block.first(qMin(available, block.size())));
                 truncated = block.size() > available;
                 return !truncated;
             }).isEmpty();
    } else {
        data = file.read(limit + 1);
        ok = file.error() == QFileDevice::NoError;
        truncated = data.size() > limit;
        if (truncated) {
            data.truncate(limit);
        }
    }
    return data;
}

QByteArray readWorldDat(const Folder& folder, const QString& name = "level.dat")
{
    bool ok = false;
    bool truncated = false;
    const auto bytes = readBounded(openRegular(folder.fd(), name), true, g_maxNbtBytes, ok, truncated);
    return ok && !truncated ? bytes : QByteArray();
}

std::optional<World::LevelMetadata> worldData(const Folder& world)
{
    const auto bytes = readWorldDat(world);
    return bytes.isEmpty() ? std::nullopt : World::readLevelMetadata(bytes);
}

QJsonObject describeWorld(const Folder& world, const World::LevelMetadata& data)
{
    QJsonObject result;
    if (!data.name.isEmpty()) {
        result.insert("name", data.name);
    }
    if (const auto icon = fileInfo(world.fd(), "icon.png"); icon && isRegular(*icon)) {
        result.insert("iconPath", QDir(world.path).filePath("icon.png"));
    }
    if (data.lastPlayed) {
        result.insert("lastPlayed", static_cast<qint64>(*data.lastPlayed));
    }
    if (data.gameType.original) {
        result.insert("detail", data.gameType.toLogString());
    }

    auto seed = data.seed;
    if (!seed) {
        QString ignored;
        const auto folder = childFolder(world, { "data", "minecraft" }, false, ignored);
        const auto bytes = readWorldDat(folder, "world_gen_settings.dat");
        if (!bytes.isEmpty()) {
            seed = World::readWorldGenSeed(bytes);
        }
    }
    if (seed) {
        result.insert("seed", QString::number(*seed));
    }
    return result;
}

bool copyRegular(const Folder& source,
                 const QString& from,
                 const Folder& destination,
                 const QString& to,
                 const struct stat* expected = nullptr)
{
    const auto input = openRegular(source.fd(), from);
    struct stat before = {};
    struct stat after = {};
    if (!input || (expected && (::fstat(input.get(), &before) != 0 || fileRevision(before) != fileRevision(*expected)))) {
        return false;
    }
    const Descriptor output(openFileAt(destination.fd(), QFile::encodeName(to).constData(), g_newFileFlags, 0600));
    QFile reader;
    QFile writer;
    if (!output || !reader.open(input.get(), QIODevice::ReadOnly) || !writer.open(output.get(), QIODevice::WriteOnly)) {
        return false;
    }
    while (!reader.atEnd()) {
        const auto bytes = reader.read(64LL * 1024);
        if (bytes.isEmpty() || writer.write(bytes) != bytes.size()) {
            return false;
        }
    }
    return reader.error() == QFileDevice::NoError && writer.flush() &&
           ((expected == nullptr) || (::fstat(input.get(), &after) == 0 && fileRevision(after) == fileRevision(*expected)));
}

bool copyEntry(const Folder& source, const QString& from, const Folder& destination, const QString& to, int depth = 0)
{
    const auto info = fileInfo(source.fd(), from);
    if (!info || !validName(to) || depth >= g_maxDirectoryDepth) {
        return false;
    }
    if (S_ISDIR(info->st_mode)) {
        QString error;
        const auto original = childFolder(source, { from }, false, error);
        if (!original.descriptor || ::mkdirat(destination.fd(), QFile::encodeName(to).constData(), 0700) != 0) {
            return false;
        }
        const auto target = childFolder(destination, { to }, false, error);
        bool ok = false;
        const auto names = directoryNames(original, ok);
        return target.descriptor && ok &&
               std::ranges::all_of(names, [&](const QString& name) { return copyEntry(original, name, target, name, depth + 1); });
    }
    return copyRegular(source, from, destination, to);
}

void removeStagedFiles(const Folder& folder, int depth = 0)
{
    if (!folder.descriptor || depth >= g_maxDirectoryDepth) {
        return;
    }
    bool ok = false;
    const auto names = directoryNames(folder, ok);
    for (const auto& name : names) {
        const auto info = fileInfo(folder.fd(), name);
        if (!info) {
            continue;
        }
        const auto directory = S_ISDIR(info->st_mode);
        if (directory) {
            QString ignored;
            removeStagedFiles(childFolder(folder, { name }, false, ignored), depth + 1);
        }
        ::unlinkat(folder.fd(), QFile::encodeName(name).constData(), directory ? AT_REMOVEDIR : 0);
    }
}

class Staging {
   public:
    explicit Staging(const Folder& parent) : m_parent(parent)
    {
        const auto candidate = ".sheep-content-" + QUuid::createUuid().toString(QUuid::Id128);
        if (::mkdirat(parent.fd(), QFile::encodeName(candidate).constData(), 0700) != 0) {
            return;
        }
        m_name = candidate;
        QString ignored;
        folder = childFolder(parent, { m_name }, false, ignored);
    }

    ~Staging()
    {
        if (m_name.isEmpty()) {
            return;
        }
        removeStagedFiles(folder);
        ::unlinkat(m_parent.fd(), QFile::encodeName(m_name).constData(), AT_REMOVEDIR);
    }

    Folder folder;

   private:
    const Folder& m_parent;
    QString m_name;
};

bool extractWorldZip(Descriptor input, const Folder& target, QString& error)
{
    if (!input) {
        error = tr("Could not open the world ZIP file.");
        return false;
    }
    MMCZip::ArchiveReader reader(input.get());
    qsizetype count = 0;
    qint64 expanded = 0;
    const auto result = reader.parse([&](MMCZip::ArchiveReader::File* entry) -> Result<> {
        const auto directory = entry->isDirectory();
        if (++count > g_maxArchiveEntries || entry->isLink() || (!entry->isFile() && !directory)) {
            return std::unexpected(tr("The world ZIP contains too many entries, links, or unsupported files."));
        }
        const auto entryPath = entry->filename();
        auto path = entryPath;
        while (path.startsWith("./")) {
            path.remove(0, 2);
        }
        if (directory && path.endsWith('/')) {
            path.chop(1);
        }
        if (directory && entryPath == "./") {
            return {};
        }
        auto components = path.split('/');
        if (components.size() >= g_maxDirectoryDepth - 2 ||
            std::ranges::any_of(components, [](const QString& name) { return !validName(name); })) {
            return std::unexpected(tr("The world ZIP contains an invalid path."));
        }
        const auto name = directory ? QString{} : components.takeLast();
        const auto folder = childFolder(target, components, true, error);
        if (!folder.descriptor) {
            return std::unexpected(error);
        }
        if (directory) {
            return {};
        }

        const Descriptor descriptor(openFileAt(folder.fd(), QFile::encodeName(name).constData(), g_newFileFlags, 0600));
        QFile file;
        if (!descriptor || !file.open(descriptor.get(), QIODevice::WriteOnly)) {
            return std::unexpected(tr("Could not stage a file from the world ZIP."));
        }
        std::array<char, 64UL * 1024> buffer{};
        for (;;) {
            const auto size = entry->read(buffer.data(), buffer.size());
            if (size == 0) {
                break;
            }
            if (size < 0 || size > g_maxExpandedWorldBytes - expanded || file.write(buffer.data(), size) != size) {
                return std::unexpected(tr("The world ZIP could not be read or exceeds the size limit."));
            }
            expanded += size;
        }
        if (!file.flush()) {
            return std::unexpected(tr("Could not save a file from the world ZIP."));
        }
        return {};
    });
    if (!result) {
        error = result.error();
        return false;
    }
    return true;
}

bool stageWorldZip(const Folder& source, const QString& archiveName, const Folder& destination, const QString& name, QString& error)
{
    const Staging extraction(destination);
    const auto unpacked = childFolder(extraction.folder, { "unpacked" }, true, error);
    if (!unpacked.descriptor) {
        error = tr("Could not stage the world ZIP file.");
        return false;
    }
    if (!extractWorldZip(openRegular(source.fd(), archiveName), unpacked, error)) {
        return false;
    }
    if (worldData(unpacked)) {
        if (moveNew(extraction.folder.fd(), "unpacked", destination.fd(), name)) {
            return true;
        }
    } else {
        QString world;
        bool ok = false;
        const auto names = directoryNames(unpacked, ok);
        for (const auto& entry : names) {
            const auto info = fileInfo(unpacked.fd(), entry);
            if (!info || !S_ISDIR(info->st_mode) || entry.startsWith('.') || entry == "__MACOSX") {
                continue;
            }
            QString ignored;
            if (worldData(childFolder(unpacked, { entry }, false, ignored))) {
                if (!world.isEmpty()) {
                    error = tr("The ZIP contains more than one Minecraft world.");
                    return false;
                }
                world = entry;
            }
        }
        if (ok && !world.isEmpty() && moveNew(unpacked.fd(), world, destination.fd(), name)) {
            return true;
        }
    }
    error = tr("Could not find and install a world with a valid level.dat in the ZIP.");
    return false;
}

bool writeZipFile(MMCZip::ArchiveWriter& writer, const Folder& folder, const QString& name, const QString& path, qint64& expanded)
{
    const auto descriptor = openRegular(folder.fd(), name);
    struct stat info = {};
    if (!descriptor || ::fstat(descriptor.get(), &info) != 0 || info.st_size > g_maxExpandedWorldBytes - expanded) {
        return false;
    }

    QFile file;
    if (!file.open(descriptor.get(), QIODevice::ReadOnly) ||
        !writer.addFile(path, file, info.st_size, QDateTime::fromSecsSinceEpoch(info.st_mtime))) {
        return false;
    }
    expanded += info.st_size;
    return true;
}

bool writeZipTree(MMCZip::ArchiveWriter& writer,
                  const Folder& folder,
                  const QString& path,
                  qsizetype& count,
                  qint64& expanded,
                  int depth = 0)
{
    if (!folder.descriptor || ++count > g_maxArchiveEntries || depth >= g_maxDirectoryDepth - 3 || !writer.addDirectory(path)) {
        return false;
    }

    bool ok = false;
    const auto names = directoryNames(folder, ok);
    if (!ok) {
        return false;
    }
    for (const auto& name : names) {
        if (depth == 0 && name == "session.lock") {
            continue;
        }
        const auto info = fileInfo(folder.fd(), name);
        if (!info) {
            return false;
        }
        const auto relative = path + '/' + name;
        if (S_ISDIR(info->st_mode)) {
            QString ignored;
            const auto child = childFolder(folder, { name }, false, ignored);
            if (!writeZipTree(writer, child, relative, count, expanded, depth + 1)) {
                return false;
            }
        } else if (++count > g_maxArchiveEntries || !writeZipFile(writer, folder, name, relative, expanded)) {
            return false;
        }
    }
    return true;
}

bool packWorldZip(const Folder& world, const QString& worldName, const Folder& staging, const QString& name)
{
    const Descriptor destination(openFileAt(staging.fd(), QFile::encodeName(name).constData(), g_newFileFlags, 0600));
    MMCZip::ArchiveWriter writer(name);
    if (!destination || !writer.open(destination.get())) {
        return false;
    }
    qsizetype count = 0;
    qint64 expanded = 0;
    return writeZipTree(writer, world, worldName, count, expanded) && writer.close().has_value();
}

QJsonObject exportWorld(const Folder& instance, const Folder& worlds, const QJsonObject& params, QString& error)
{
    const auto id = params.value("id").toString();
    const auto name = id + ".zip";
    if (!validName(id) || id.startsWith('.') || !validName(name)) {
        error = tr("Choose a world to export.");
        return {};
    }
    const auto world = childFolder(worlds, { id }, false, error);
    if (!worldData(world)) {
        error = tr("Could not read level.dat for this world.");
        return {};
    }
    const auto exports = childFolder(instance, { "exports" }, true, error);
    if (!exports.descriptor) {
        return {};
    }
    if (fileInfo(exports.fd(), name)) {
        error = tr("An export with this name already exists in the instance exports folder.");
        return {};
    }
    const Staging staging(exports);
    if (!staging.folder.descriptor || !packWorldZip(world, id, staging.folder, name) ||
        !moveNew(staging.folder.fd(), name, exports.fd(), name)) {
        error = tr("Could not create the world ZIP. Linked and special files are not supported.");
        return {};
    }
    return { { "path", QDir(exports.path).filePath(name) } };
}

struct Section {
    QString key;
    QString folder;
    QStringList suffixes;
    bool folders = false;
    bool toggle = false;
};

std::optional<Section> sectionFor(const QString& kind)
{
    if (kind == "mods" || kind == "coremods" || kind == "nilmods") {
        return Section{
            .key = kind,
            .folder = kind,
            .suffixes = { ".jar", ".zip", ".litemod", ".nilmod" },
            .folders = true,
            .toggle = true,
        };
    }
    if (kind == "resourcepacks" || kind == "texturepacks" || kind == "shaderpacks" || kind == "datapacks") {
        return Section{ .key = kind, .folder = kind, .suffixes = { ".zip" }, .folders = true, .toggle = true };
    }
    if (kind == "worlds") {
        return Section{ .key = kind, .folder = "saves", .suffixes = {}, .folders = true };
    }
    if (kind == "screenshots") {
        return Section{ .key = kind, .folder = kind, .suffixes = {} };
    }
    if (kind == "logs" || kind == "servers") {
        return Section{ .key = kind, .folder = "", .suffixes = {} };
    }
    return std::nullopt;
}

bool disabled(const QString& name)
{
    return name.endsWith(g_disabledSuffix);
}

QString enabledName(QString name)
{
    if (disabled(name)) {
        name.chop(QLatin1StringView(g_disabledSuffix).size());
    }
    return name;
}

bool allowed(const Section& section, const QString& id, const struct stat& info)
{
    if (!validName(id) || id.startsWith('.')) {
        return false;
    }
    if (S_ISDIR(info.st_mode)) {
        return section.folders;
    }
    if (!isRegular(info)) {
        return false;
    }
    if (section.key == "screenshots") {
        return ScreenShot::acceptsFilename(id, true);
    }
    const auto name = section.toggle ? enabledName(id) : id;
    return std::ranges::any_of(section.suffixes, [&](const auto& suffix) { return name.endsWith(suffix, Qt::CaseInsensitive); });
}

bool hasModFiles(const Folder& game, const QString& key)
{
    const auto section = sectionFor(key);
    if (!section) {
        return false;
    }
    QString ignored;
    const auto folder = childFolder(game, { section->folder }, false, ignored);
    bool readable = false;
    const auto names = directoryNames(folder, readable);
    return readable && std::ranges::any_of(names, [&](const auto& name) {
               const auto info = fileInfo(folder.fd(), name);
               return info && isRegular(*info) && allowed(*section, name, *info);
           });
}

QJsonObject fileItem(const Folder& folder, const Section& section, const QString& id, const struct stat& info)
{
    const auto canToggle = section.toggle && isRegular(info);
    return {
        { "id", id },
        { "name", canToggle ? enabledName(id) : id },
        { "path", QDir(folder.path).filePath(id) },
        { "enabled", !canToggle || !disabled(id) },
        { "canToggle", canToggle },
        { "kind", S_ISDIR(info.st_mode) ? "directory" : "file" },
        { "size", static_cast<qint64>(info.st_size) },
        { "modified", static_cast<qint64>(info.st_mtime) * 1000 },
    };
}

QJsonObject listing(const Folder& folder, const Section& section, QString& error)
{
    QJsonArray items;
    bool ok = false;
    auto names = directoryNames(folder, ok);
    if (!ok) {
        error = tr("Could not read the content folder.");
        return {};
    }
    names.sort(Qt::CaseInsensitive);
    for (const auto& id : names) {
        const auto info = fileInfo(folder.fd(), id);
        if (!info || !allowed(section, id, *info)) {
            continue;
        }
        auto item = fileItem(folder, section, id, *info);
        if (section.key == "worlds") {
            QString ignored;
            const auto world = childFolder(folder, { id }, false, ignored);
            const auto root = worldData(world);
            if (!root) {
                continue;
            }
            struct stat identity = {};
            if (::fstat(world.fd(), &identity) != 0) {
                continue;
            }
            item.insert("worldIdentity", QString("%1:%2").arg(identity.st_dev).arg(identity.st_ino));
            const auto metadata = describeWorld(world, *root);
            for (auto it = metadata.begin(); it != metadata.end(); ++it) {
                item.insert(it.key(), it.value());
            }
        }
        items.append(item);
    }
    return { { "directory", folder.path }, { "items", items } };
}

std::optional<QStringList> strings(const QJsonValue& value, bool names)
{
    if (!value.isArray() || value.toArray().isEmpty() || value.toArray().size() > g_maxBatch) {
        return std::nullopt;
    }
    QStringList result;
    for (const auto& item : value.toArray()) {
        const auto string = item.toString();
        if ((names && !validName(string)) || string.isEmpty() || result.contains(string)) {
            return std::nullopt;
        }
        result.append(string);
    }
    return result;
}

bool isCurrentFolder(const Folder& folder)
{
    QString ignored;
    const auto current = openAbsolute(folder.path, ignored);
    struct stat expected = {};
    struct stat actual = {};
    return current.descriptor && ::fstat(folder.fd(), &expected) == 0 && ::fstat(current.fd(), &actual) == 0 &&
           expected.st_dev == actual.st_dev && expected.st_ino == actual.st_ino;
}

bool trashEntry(const Folder& folder, const QString& name)
{
    // Prism's Trash API needs a path to retain the item's original location.
    const auto info = fileInfo(folder.fd(), name);
    return info && (isRegular(*info) || S_ISDIR(info->st_mode)) && isCurrentFolder(folder) && FS::trash(QDir(folder.path).filePath(name));
}

std::optional<QStringList> selectedIds(const QJsonObject& params, bool names = true)
{
    return strings(params.contains("ids") ? params.value("ids") : QJsonValue(QJsonArray{ params.value("id") }), names);
}

struct ResourceMetadata {
    int index;
    QString filename;
    QString revision;
};

constexpr auto g_modUpdateLocks = "SheepModUpdateLocks";

QVariantMap modUpdateLocks(MinecraftInstance* instance)
{
    const auto value = instance->settings()->getOrRegisterSetting(g_modUpdateLocks, "{}")->get().toString();
    return Json::toMap(value);
}

struct ResourceSnapshot {
    std::unique_ptr<ResourceFolderModel> model;
    QHash<QString, QString> revisions;
    QHash<QString, QList<ResourceMetadata>> metadata;
    std::vector<Folder> indexes;
    QJsonObject updateInfo;
};

ResourceSnapshot loadResources(MinecraftInstance* instance,
                               const Folder& folder,
                               const Section& section,
                               QString& error,
                               bool resetMetadata,
                               const QString& updateTarget = {})
{
    ResourceSnapshot snapshot;
    snapshot.model = instance->createResourceModel(section.key, QDir(folder.path), false);
    QFileInfoList files;
    bool ok = false;
    auto names = directoryNames(folder, ok);
    if (!ok) {
        error = tr("Could not read the content folder.");
        return {};
    }
    names.sort(Qt::CaseInsensitive);
    for (const auto& name : names) {
        const auto info = fileInfo(folder.fd(), name);
        if (info && allowed(section, name, *info)) {
            files.append(QFileInfo(QDir(folder.path).filePath(name)));
            snapshot.revisions.insert(name, fileRevision(*info));
        }
    }

    QList<Metadata::ModStruct> metadata;
    auto* const settings = APPLICATION->settings();
    if (resetMetadata || !settings->get("ModMetadataDisabled").toBool()) {
        QString indexError;
        snapshot.indexes.push_back(childFolder(folder, { ".index" }, false, indexError));
        // Shader packs use their resource folder as the index. Read the legacy
        // index first so an up-to-date entry takes precedence without migrating it.
        if (snapshot.model->indexDir() == snapshot.model->dir()) {
            snapshot.indexes.push_back(childFolder(folder, {}, false, indexError));
        }
        if (resetMetadata && !indexError.isEmpty()) {
            error = section.key == "resourcepacks" ? tr("Could not open the resource pack metadata folder.")
                                                   : tr("Could not open the update metadata folder.");
            return {};
        }
        for (int i = 0; std::cmp_less(i, snapshot.indexes.size()); ++i) {
            const auto& index = snapshot.indexes[i];
            auto entries = directoryNames(index, ok);
            if (resetMetadata && !ok) {
                error = tr("Could not read the update metadata folder.");
                return {};
            }
            entries.sort();
            for (const auto& entry : entries) {
                if (!entry.endsWith(".pw.toml") || entry.startsWith('.')) {
                    continue;
                }
                const auto descriptor = openRegular(index.fd(), entry);
                QFile file;
                struct stat before = {};
                struct stat after = {};
                constexpr qint64 maxMetadataBytes = 1024LL * 1024;
                if (!descriptor || ::fstat(descriptor.get(), &before) != 0 || before.st_size > maxMetadataBytes ||
                    !file.open(descriptor.get(), QIODevice::ReadOnly)) {
                    continue;
                }
                const auto bytes = file.read(maxMetadataBytes + 1);
                if (bytes.size() > maxMetadataBytes || ::fstat(descriptor.get(), &after) != 0 ||
                    fileRevision(before) != fileRevision(after)) {
                    continue;
                }
                const auto item = Packwiz::V1::parseModIndex(bytes, entry);
                if (!item.isValid() || !validName(item.filename) ||
                    (!snapshot.revisions.contains(item.filename) && !snapshot.revisions.contains(item.filename + g_disabledSuffix))) {
                    continue;
                }
                if (!updateTarget.isEmpty() && (item.filename == updateTarget || item.filename == enabledName(updateTarget))) {
                    if (!snapshot.updateInfo.isEmpty()) {
                        error = tr("Multiple metadata entries refer to this resource. Resolve them before updating.");
                        return {};
                    }
                    snapshot.updateInfo = {
                        { "updateLocked", item.lockUpdate },
                        { "indexFile", entry },
                        { "revision", fileRevision(after) },
                        { "rootIndex", i != 0 },
                        { "curseforge", item.provider == ModPlatform::ResourceProvider::FLAME },
                        { "projectId", item.projectId.toString() },
                    };
                }
                metadata.append(item);
                snapshot.metadata[item.filename].append({ .index = i, .filename = entry, .revision = fileRevision(after) });
            }
        }
    }
    if (!updateTarget.isEmpty()) {
        const auto name = enabledName(updateTarget);
        if (!snapshot.revisions.contains(updateTarget) ||
            (snapshot.revisions.contains(name) && snapshot.revisions.contains(name + g_disabledSuffix))) {
            error = tr("The selected resource is missing or has duplicate copies. Refresh the folder before updating.");
            return {};
        }
        if (snapshot.updateInfo.isEmpty()) {
            snapshot.updateInfo.insert("rootIndex", snapshot.model->indexDir() == snapshot.model->dir());
        }
        if (section.key == "mods") {
            const auto locks = modUpdateLocks(instance);
            const auto lock = locks.constFind(name);
            if (lock != locks.cend()) {
                snapshot.updateInfo.insert("updateLocked", lock->toBool());
            }
        }
        return snapshot;
    }
    const auto version = !metadata.isEmpty() && settings->get("ShowModIncompat").toBool()
                             ? instance->getPackProfile()->storedComponentVersion("net.minecraft")
                             : QString{};
    snapshot.model->loadSnapshot(files, metadata, version);
    return snapshot;
}

bool readModDetails(const Folder& folder, const ResourceSnapshot& snapshot, Mod& mod)
{
    if (mod.type() != ResourceType::ZIPFILE && mod.type() != ResourceType::LITEMOD) {
        return false;
    }
    const auto descriptor = openRegular(folder.fd(), mod.internalId());
    struct stat info = {};
    if (!descriptor || ::fstat(descriptor.get(), &info) != 0 || snapshot.revisions.value(mod.internalId()) != fileRevision(info)) {
        return false;
    }
    return ModUtils::process(mod, descriptor.get());
}

QByteArray readPackMetadata(const Folder& folder, const Resource& pack, const QString& name)
{
    constexpr qsizetype maxPackMetadata = 1024LL * 1024;
    if (pack.type() == ResourceType::ZIPFILE) {
        const auto descriptor = openRegular(folder.fd(), pack.internalId());
        if (descriptor) {
            MMCZip::ArchiveReader archive(descriptor.get(), maxPackMetadata);
            auto content = archive.readFile(name);
            if (content) {
                return std::move(content.value());
            }
        }
    } else if (pack.type() == ResourceType::FOLDER) {
        QString ignored;
        const auto packFolder = childFolder(folder, { pack.internalId() }, false, ignored);
        bool ok = false;
        bool truncated = false;
        auto content = readBounded(openRegular(packFolder.fd(), name), false, maxPackMetadata, ok, truncated);
        if (ok && !truncated) {
            return content;
        }
    }
    return {};
}

QString resourceDisplayText(const QString& text, qsizetype limit = 256)
{
    if (text.size() <= limit) {
        return text;
    }
    if (text.at(limit - 2).isHighSurrogate()) {
        --limit;
    }
    return text.left(limit - 1) + QChar(0x2026);
}

void appendPackText(QString& text, const QJsonValue& component, int depth = 0)
{
    if (depth > 32 || text.size() > 2048) {
        return;
    }
    if (component.isArray()) {
        for (const auto& part : component.toArray()) {
            appendPackText(text, part, depth + 1);
        }
    } else if (component.isObject()) {
        text += component["text"].toString();
        appendPackText(text, component["extra"], depth + 1);
    } else {
        text += component.toVariant().toString();
    }
}

QJsonObject resourceDetails(const Folder& folder, const ResourceSnapshot& snapshot, Resource& resource)
{
    auto* mod = dynamic_cast<Mod*>(&resource);
    auto* dataPack = dynamic_cast<DataPack*>(&resource);
    auto* texturePack = dynamic_cast<TexturePack*>(&resource);
    QJsonObject details;
    const auto setText = [&details](const QString& key, const QString& value) {
        if (!value.trimmed().isEmpty()) {
            details.insert(key, resourceDisplayText(value, key == "description" ? 2048 : 256));
        }
    };

    if (mod) {
        if (readModDetails(folder, snapshot, *mod)) {
            setText("description", mod->description());
            setText("authors", mod->authors().join(", "));
            QStringList licenses;
            for (const auto& license : mod->licenses()) {
                licenses.append(license.name.isEmpty() ? license.url : license.name);
            }
            setText("license", licenses.join(", "));
        }
        setText("version", mod->version());
    } else if (dataPack) {
        auto data = readPackMetadata(folder, resource, "pack.mcmeta");
        QString description;
        appendPackText(description, QJsonDocument::fromJson(data).object().value("pack")["description"]);
        if (!data.isEmpty() && DataPackUtils::processMCMeta(dataPack, std::move(data))) {
            setText("description", description);
            if (dataPack->packFormat() > 0) {
                details.insert("packFormat", dataPack->packFormat());
            }
        }
    } else if (texturePack) {
        auto data = readPackMetadata(folder, resource, "pack.txt");
        if (!data.isEmpty() && TexturePackUtils::processPackTXT(*texturePack, std::move(data))) {
            setText("description", texturePack->description());
        }
    }
    if (const auto meta = resource.metadata()) {
        if (!details.contains("version")) {
            setText("version", meta->versionNumber);
        }
        setText("provider", resource.provider());
    }
    auto homepage = resource.homepage();
    if (const auto meta = resource.metadata(); meta && meta->provider == ModPlatform::ResourceProvider::MODRINTH) {
        using Type = ModPlatform::ResourceType;
        const auto section = snapshot.model->id();
        auto type = Type::Mod;
        if (section == "resourcepacks" || section == "texturepacks") {
            type = Type::ResourcePack;
        } else if (section == "datapacks") {
            type = Type::DataPack;
        } else if (section == "shaderpacks") {
            type = Type::ShaderPack;
        }
        homepage = QString("https://modrinth.com/%1/%2").arg(Modrinth::Parse::resourceTypeParameter(type), meta->projectId.toString());
    }
    if (!homepage.isEmpty() && homepage.size() <= 8192) {
        details.insert("homepage", homepage);
    }
    return details;
}

QJsonObject exportModMetadata(const Folder& folder, const ResourceSnapshot& snapshot, const QJsonObject& params, QString& error)
{
    auto* model = qobject_cast<ModFolderModel*>(snapshot.model.get());
    if (!model || !params.value("ids").isArray()) {
        error = tr("Choose installed mods to export.");
        return {};
    }

    const QStringList formats{ "html", "markdown", "text", "json", "csv", "custom" };
    const auto format = formats.indexOf(params.value("format").toString());
    const auto lineTemplate = params.value("template").toString();
    const auto flags = params.value("fields").toInt(-1);
    constexpr int maxTemplateLength = 4096;
    if (format < 0 || flags < 0 || flags > 15 || lineTemplate.size() > maxTemplateLength ||
        (format == ExportToModList::CUSTOM && lineTemplate.isEmpty())) {
        error = tr("Choose an export format and a supported template.");
        return {};
    }

    QSet<QString> ids;
    for (const auto& value : params.value("ids").toArray()) {
        const auto id = value.toString();
        if (!validName(id) || ids.contains(id)) {
            error = tr("The mod export selection is invalid.");
            return {};
        }
        ids.insert(id);
    }

    auto mods = model->allMods();
    if (!ids.isEmpty()) {
        mods.removeIf([&](const Mod* mod) { return !ids.contains(mod->internalId()); });
        if (mods.size() != ids.size()) {
            error = tr("Some selected mods are unavailable. Reopen the mod list and select them again.");
            return {};
        }
    }
    if (mods.isEmpty()) {
        error = tr("There are no installed mods to export.");
        return {};
    }

    constexpr qsizetype maxExportBytes = 2LL * 1024 * 1024;
    qsizetype remaining = maxExportBytes;
    for (auto* mod : mods) {
        readModDetails(folder, snapshot, *mod);
        const auto id = mod->internalId();
        const auto info = fileInfo(folder.fd(), id);
        if (!info || fileRevision(*info) != snapshot.revisions.value(id)) {
            error = tr("An installed mod changed. Reopen the mod list and select it again.");
            return {};
        }

        auto version = mod->version();
        if (version.isEmpty() && mod->metadata()) {
            version = mod->metadata()->version().toString();
        }
        const auto authors = mod->authors();
        remaining -= mod->name().size() + mod->modId().size() + mod->homepage().size() + version.size() + id.size();
        for (const auto& author : authors) {
            remaining -= author.size() + 2;
        }
        if (remaining < 0) {
            error = tr("The selected mod metadata is too large. Select fewer mods.");
            return {};
        }

        const auto& source = mod->details();
        ModDetails retained;
        retained.mod_id = source.mod_id;
        retained.name = source.name;
        retained.version = source.version;
        retained.homeurl = source.homeurl;
        retained.authors = authors;
        mod->finishResolvingWithDetails(std::move(retained));
    }
    if (!isCurrentFolder(folder)) {
        error = tr("The installed mods folder changed. Reopen the mod list and try again.");
        return {};
    }
    std::ranges::stable_sort(mods, [](const Mod* first, const Mod* second) {
        if (first->name() == second->name()) {
            return first->internalId() < second->internalId();
        }
        return first->name() < second->name();
    });

    const auto text = format == ExportToModList::CUSTOM
                          ? ExportToModList::exportToModList(mods, lineTemplate, maxExportBytes)
                          : ExportToModList::exportToModList(mods, static_cast<ExportToModList::Formats>(format),
                                                             ExportToModList::OptionalData::fromInt(flags), maxExportBytes);
    if (!text) {
        error = tr("The metadata export is too large. Select fewer mods or fields.");
        return {};
    }
    return { { "text", *text } };
}

QString resourceSortSetting(const ResourceFolderModel& model)
{
    return QString("UI/%1_Page/SortColumn").arg(model.id());
}

bool saveResourcePreference(SettingsObject* object,
                            const Folder& folder,
                            const QString& fileName,
                            const std::function<void(INIFile&)>& update,
                            bool allowCreate = false)
{
    auto* settings = qobject_cast<INISettingsObject*>(object);
    if (!settings || !folder.descriptor || !validName(fileName)) {
        return false;
    }
    const auto before = fileInfo(folder.fd(), fileName);
    const bool creating = !before && allowCreate && errno == ENOENT;
    if (!creating && (!before || !isRegular(*before) || ((before->st_mode & 0222U) == 0))) {
        return false;
    }

    INIFile config;
    if (before) {
        bool ok = false;
        bool truncated = false;
        const auto bytes = readBounded(openRegular(folder.fd(), fileName), false, 16LL * 1024 * 1024, ok, truncated);
        if (!ok || truncated || (!allowCreate && bytes.isEmpty()) || !config.loadFile(bytes)) {
            return false;
        }
    }
    update(config);
    const auto after = fileInfo(folder.fd(), fileName);
    if ((creating ? after.has_value() || errno != ENOENT : !after || fileRevision(*before) != fileRevision(*after)) ||
        !isCurrentFolder(folder)) {
        return false;
    }
    return config.saveFile(FS::PathCombine(folder.path, fileName)) && settings->reloadFromSnapshot(config);
}

QString resourceVisibilitySetting(const ResourceFolderModel& model)
{
    return QString("UI/%1_Page/ColumnsVisibility").arg(model.id());
}

QString resourceVisibilityOverride(const ResourceFolderModel& model)
{
    return QString("UI/%1_Page/ColumnsOverride").arg(model.id());
}

bool overridesResourceVisibility(const ResourceFolderModel& model)
{
    return model.instance()->settings()->getOrRegisterSetting(resourceVisibilityOverride(model), false)->get().toBool();
}

SettingsObject* resourceVisibilitySettings(const ResourceFolderModel& model)
{
    return overridesResourceVisibility(model) ? model.instance()->settings() : APPLICATION->settings();
}

QString defaultResourceVisibility(const ResourceFolderModel& model)
{
    if (dynamic_cast<const ModFolderModel*>(&model)) {
        return Json::fromMap({ { "Version", true } });
    }
    return ResourceFolderModel::defaultColumnVisibility();
}

QVariantMap resourceVisibility(const ResourceFolderModel& model)
{
    const auto setting =
        resourceVisibilitySettings(model)->getOrRegisterSetting(resourceVisibilitySetting(model), defaultResourceVisibility(model));
    return Json::toMap(setting->get().toString());
}

bool resourceColumnVisible(const ResourceFolderModel& model, const QString& key, const QVariantMap& visibility)
{
    const auto index = model.columnNames(false).indexOf(key);
    if (dynamic_cast<const ModFolderModel*>(&model) && (key == "Enable" || key == "Requires" || key == "Required By")) {
        return false;
    }
    return index >= 0 && (!model.canHideColumn(static_cast<int>(index)) || visibility.value(key).toBool());
}

QString resourceOrderSetting(const ResourceFolderModel& model)
{
    return QString("UI/%1_Page/ManualOrder").arg(model.id());
}

QJsonObject resourceSort(const ResourceFolderModel& model, const QVariantMap& visibility)
{
    const auto setting = model.instance()->settings()->getOrRegisterSetting(resourceSortSetting(model), "Name ^");
    auto column = setting->get().toString();
    const bool descending = column.endsWith(" v");
    if (descending || column.endsWith(" ^")) {
        column.chop(2);
    }
    if (column == "Manual" && dynamic_cast<const ModFolderModel*>(&model)) {
        const auto orderKey = resourceOrderSetting(model);
        const auto order = model.instance()->settings()->getOrRegisterSetting(orderKey, "[]")->get().toString();
        const auto names = QJsonDocument::fromJson(order.toUtf8()).array();
        return { { "column", "Manual" }, { "descending", false }, { "manualOrder", names } };
    }
    if (!resourceColumnVisible(model, column, visibility)) {
        return { { "column", "Name" }, { "descending", false } };
    }
    return { { "column", column }, { "descending", descending } };
}

QJsonObject saveResourceSort(const ResourceFolderModel& model, const Folder& folder, const QJsonObject& params, QString& error)
{
    const auto column = params.value("column").toString();
    const auto descending = params.value("descending");
    const auto visibility = resourceVisibility(model);
    if (!resourceColumnVisible(model, column, visibility) || !descending.isBool()) {
        error = tr("Choose a visible resource sort column.");
        return {};
    }
    const auto key = resourceSortSetting(model);
    auto* settings = model.instance()->settings();
    settings->getOrRegisterSetting(key, "Name ^");
    const auto update = [&](INIFile& config) { config.set(key, column + (descending.toBool() ? " v" : " ^")); };
    if (!saveResourcePreference(settings, folder, "instance.cfg", update)) {
        error = tr("Could not save the resource sort order. Check the instance configuration and try again.");
        return {};
    }
    return resourceSort(model, visibility);
}

QJsonObject saveResourceOrder(const ResourceFolderModel& model, const Folder& folder, const QJsonObject& params, QString& error)
{
    const auto order = params.value("ids").toArray();
    QSet<QString> seen;
    if (!dynamic_cast<const ModFolderModel*>(&model) || order.size() < 2 || order.size() > 8192) {
        error = tr("Could not save the mod row order.");
        return {};
    }
    for (const auto& item : order) {
        const auto name = item.toString();
        if (!validName(name) || name.size() > 255 || seen.contains(name)) {
            error = tr("Could not save the mod row order.");
            return {};
        }
        seen.insert(name);
    }
    auto* settings = model.instance()->settings();
    const auto sortKey = resourceSortSetting(model);
    const auto orderKey = resourceOrderSetting(model);
    settings->getOrRegisterSetting(sortKey, "Name ^");
    settings->getOrRegisterSetting(orderKey, "[]");
    const auto update = [&](INIFile& config) {
        config.set(sortKey, QStringLiteral("Manual"));
        config.set(orderKey, QString::fromUtf8(QJsonDocument(order).toJson(QJsonDocument::Compact)));
    };
    if (!saveResourcePreference(settings, folder, "instance.cfg", update)) {
        error = tr("Could not save the mod row order. Check the instance configuration and try again.");
        return {};
    }
    return resourceSort(model, resourceVisibility(model));
}

QJsonArray resourceColumns(const ResourceFolderModel& model, const QVariantMap& visibility)
{
    const auto keys = model.columnNames(false);
    const auto labels = model.columnNames();
    QJsonArray columns;
    for (int column = 0; column < keys.size(); ++column) {
        const auto& key = keys.at(column);
        const auto label = key == "Enable" ? tr("Status") : labels.at(column);
        const auto hideable = model.canHideColumn(column);
        columns.append(QJsonObject{
            { "key", key },
            { "label", label },
            { "hideable", hideable },
            { "shown", !hideable || visibility.value(key).toBool() },
        });
    }
    return columns;
}

constexpr auto g_modUpdateChannel = "SheepModUpdateChannel";

QString modUpdateChannel(MinecraftInstance* instance)
{
    return instance->settings()->getOrRegisterSetting(g_modUpdateChannel, "configured")->get().toString();
}

QJsonObject saveModUpdateChannel(MinecraftInstance* instance, const Folder& folder, const QJsonObject& params, QString& error)
{
    const auto channel = params.value("channel").toString();
    if (channel != "configured" && channel != "release" && channel != "beta" && channel != "alpha") {
        error = tr("Choose a supported update channel.");
        return {};
    }
    auto* settings = instance->settings();
    settings->getOrRegisterSetting(g_modUpdateChannel, "configured");
    if (!saveResourcePreference(settings, folder, "instance.cfg", [&](INIFile& config) { config.set(g_modUpdateChannel, channel); })) {
        error = tr("Could not save the mod update channel.");
        return {};
    }
    return { { "modUpdateChannel", modUpdateChannel(instance) } };
}

QJsonObject saveModUpdateLock(MinecraftInstance* instance,
                              const Folder& instanceFolder,
                              const Folder& modsFolder,
                              const QJsonObject& params,
                              QString& error)
{
    const auto id = params.value("fileId").toString();
    const auto locked = params.value("locked");
    const auto section = sectionFor("mods");
    const auto info = validName(id) ? fileInfo(modsFolder.fd(), id) : std::nullopt;
    const auto name = enabledName(id);
    if (!locked.isBool() || !section || !info || !isRegular(*info) || !allowed(*section, id, *info) || !isCurrentFolder(modsFolder) ||
        (fileInfo(modsFolder.fd(), name) && fileInfo(modsFolder.fd(), name + g_disabledSuffix))) {
        error = tr("Choose one installed mod to change its update lock.");
        return {};
    }
    auto* settings = instance->settings();
    settings->getOrRegisterSetting(g_modUpdateLocks, "{}");
    const auto update = [&](INIFile& config) {
        auto locks = Json::toMap(config.get(g_modUpdateLocks, "{}").toString());
        locks.insert(name, locked.toBool());
        config.set(g_modUpdateLocks, Json::fromMap(locks));
    };
    if (!saveResourcePreference(settings, instanceFolder, "instance.cfg", update)) {
        error = tr("Could not save the mod update lock.");
        return {};
    }
    return { { "updateLocked", locked } };
}

QJsonObject resourceColumnPreferences(const ResourceFolderModel& model)
{
    const auto visibility = resourceVisibility(model);
    return {
        { "resourceColumns", resourceColumns(model, visibility) },
        { "overrideResourceColumns", overridesResourceVisibility(model) },
        { "resourceSort", resourceSort(model, visibility) },
    };
}

QJsonObject saveResourceVisibility(const ResourceFolderModel& model,
                                   const Folder& instanceFolder,
                                   const QString& dataRoot,
                                   const QJsonObject& params,
                                   QString& error)
{
    const auto override = params.value("override");
    const auto column = params.value("column").toString();
    const auto visible = params.value("visible");
    const auto visibilityKey = resourceVisibilitySetting(model);
    const auto defaultVisibility = defaultResourceVisibility(model);

    bool saved = false;
    if (override.isBool() && !params.contains("column") && visible.isUndefined()) {
        auto* settings = model.instance()->settings();
        const auto overrideKey = resourceVisibilityOverride(model);
        settings->getOrRegisterSetting(overrideKey, false);
        settings->getOrRegisterSetting(visibilityKey, defaultVisibility);
        const auto update = [&](INIFile& config) {
            if (override.toBool() && !config.contains(visibilityKey)) {
                config.set(visibilityKey, Json::fromMap(resourceVisibility(model)));
            }
            config.set(overrideKey, override.toBool());
        };
        saved = saveResourcePreference(settings, instanceFolder, "instance.cfg", update);
    } else if (override.isUndefined() && visible.isBool() &&
               model.canHideColumn(static_cast<int>(model.columnNames(false).indexOf(column)))) {
        auto* settings = resourceVisibilitySettings(model);
        settings->getOrRegisterSetting(visibilityKey, defaultVisibility);
        const auto update = [&](INIFile& config) {
            auto visibility = Json::toMap(config.get(visibilityKey, defaultVisibility).toString());
            visibility.insert(column, visible.toBool());
            config.set(visibilityKey, Json::fromMap(visibility));
        };
        if (overridesResourceVisibility(model)) {
            saved = saveResourcePreference(settings, instanceFolder, "instance.cfg", update);
        } else if (const auto* ini = qobject_cast<INISettingsObject*>(settings)) {
            const QFileInfo target(absolutePickerPath(QFileInfo(ini->filePath()).absoluteFilePath()));
            if (target.absolutePath() == dataRoot) {
                const auto folder = openAbsolute(dataRoot, error);
                if (error.isEmpty()) {
                    saved = saveResourcePreference(settings, folder, target.fileName(), update, true);
                }
            }
        }
    } else {
        error = tr("Choose a column visibility setting.");
        return {};
    }

    if (!saved) {
        error = tr("Could not save the resource column preferences. Check the configuration and try again.");
        return {};
    }
    return resourceColumnPreferences(model);
}

QString modTableIcon(const Folder& folder, const Mod& mod)
{
    constexpr qsizetype maxIconBytes = qsizetype{ 512 } * 1024;
    if (mod.iconPath().isEmpty() || mod.type() != ResourceType::ZIPFILE) {
        return {};
    }
    const auto descriptor = openRegular(folder.fd(), mod.internalId());
    if (!descriptor) {
        return {};
    }
    MMCZip::ArchiveReader archive(descriptor.get(), maxIconBytes);
    auto bytes = archive.readFile(mod.iconPath());
    if (!bytes) {
        return {};
    }
    QBuffer source(&bytes.value());
    if (!source.open(QIODevice::ReadOnly)) {
        return {};
    }
    QImageReader reader(&source);
    const auto size = reader.size();
    if (!size.isValid() || size.isEmpty() || size.width() > 1024 || size.height() > 1024) {
        return {};
    }
    reader.setScaledSize(size.scaled(QSize(32, 32), Qt::KeepAspectRatio));
    const auto image = reader.read();
    QByteArray png;
    QBuffer output(&png);
    if (image.isNull() || !output.open(QIODevice::WriteOnly) || !image.save(&output, "PNG")) {
        return {};
    }
    return QString::fromLatin1(png.toBase64());
}

QJsonObject resourceListing(const Folder& folder, const ResourceSnapshot& snapshot)
{
    auto& model = *snapshot.model;
    auto resources = model.allResources();
    std::ranges::stable_sort(resources, [](const Resource* a, const Resource* b) {
        return QString::compare(a->internalId(), b->internalId(), Qt::CaseInsensitive) < 0;
    });
    QList<QJsonObject> items;
    QList<Resource*> listed;
    const auto locks = model.id() == "mods" ? modUpdateLocks(model.instance()) : QVariantMap{};
    for (auto* resource : resources) {
        const auto id = resource->internalId();
        const auto info = fileInfo(folder.fd(), id);
        if (!info || (!isRegular(*info) && !S_ISDIR(info->st_mode))) {
            continue;
        }
        auto details = resourceDetails(folder, snapshot, *resource);
        const auto* const mod = dynamic_cast<const Mod*>(resource);
        const auto name = resource->metadata() || (mod && !mod->details().name.isEmpty()) ? resource->name() : QString{};
        QJsonObject item{
            { "id", id },
            { "name", name.isEmpty() ? enabledName(id) : resourceDisplayText(name) },
            { "path", resource->fileinfo().absoluteFilePath() },
            { "enabled", resource->enabled() },
            { "canToggle", isRegular(*info) },
            { "kind", S_ISDIR(info->st_mode) ? "directory" : "file" },
            { "size", static_cast<qint64>(info->st_size) },
            { "modified", resource->dateTimeChanged().toMSecsSinceEpoch() },
            { "resourceDetails", std::move(details) },
        };
        if (model.id() == "mods") {
            item.insert("updateLocked", locks.value(enabledName(id), resource->lockUpdate()).toBool());
        }
        if (resource->hasIssues()) {
            const auto version = model.instance()->getPackProfile()->storedComponentVersion("net.minecraft");
            item.insert("detail", resourceDisplayText(tr("Minecraft %1 · %2").arg(version, resource->issues().join('\n')), 2048));
        }
        items.append(std::move(item));
        listed.append(resource);
    }

    const auto keys = model.columnNames(false);
    QList<QJsonArray> ranks(items.size());
    QList<QJsonArray> values(items.size());
    QHash<QString, int> rows;
    for (int row = 0; row < model.rowCount(); ++row) {
        rows.insert(model.at(row).internalId(), row);
    }

    std::unique_ptr<QSortFilterProxyModel> proxy(ResourceFolderModel::createFilterProxyModel(nullptr));
    proxy->setSourceModel(&model);
    proxy->setSortCaseSensitivity(Qt::CaseInsensitive);
    for (int column = 0; column < keys.size(); ++column) {
        const auto& key = keys.at(column);
        proxy->sort(column, Qt::AscendingOrder);
        for (int index = 0; index < listed.size(); ++index) {
            const auto* const resource = listed.at(index);
            const auto sourceIndex = model.index(rows.value(resource->internalId()), column);
            ranks[index].append(proxy->mapFromSource(sourceIndex).row());
            // Use the model's formatted display data, with the GPUI name and status.
            const auto value = model.data(sourceIndex);
            QString text;
            if (key == "Name") {
                text = items.at(index).value("name").toString();
            } else if (key == "Enable") {
                text = resource->enabled() ? tr("Enabled") : tr("Disabled");
            } else if (value.typeId() == QMetaType::QDateTime) {
                text = value.toDateTime().toString("yyyy-MM-dd HH:mm");
            } else {
                text = value.toString();
            }
            values[index].append(resourceDisplayText(text));
        }
    }

    qsizetype remaining = 12LL * 1024 * 1024;
    for (int index = 0; index < items.size(); ++index) {
        auto& item = items[index];
        item.insert("resourceRanks", ranks.at(index));
        item.insert("resourceCells", values.at(index));
        remaining -= QJsonDocument(item).toJson(QJsonDocument::Compact).size() + 1;
        if (remaining < 0) {
            return {};
        }
    }

    QJsonArray result;
    auto iconBudget = qMin(remaining, qsizetype{ 1024 } * 1024);
    constexpr qsizetype iconFieldBytes = sizeof(R"(,"modIcon":"")") - 1;
    for (int index = 0; index < items.size(); ++index) {
        auto& item = items[index];
        if (const auto* mod = dynamic_cast<const Mod*>(listed.at(index)); mod && iconBudget > iconFieldBytes) {
            const auto icon = modTableIcon(folder, *mod);
            if (!icon.isEmpty() && icon.size() + iconFieldBytes <= iconBudget) {
                item.insert("modIcon", icon);
                iconBudget -= icon.size() + iconFieldBytes;
            }
        }
        result.append(std::move(item));
    }
    auto listing = resourceColumnPreferences(model);
    listing.insert("directory", folder.path);
    listing.insert("items", result);
    return listing;
}

bool resourceUnchanged(const Folder& folder, const ResourceSnapshot& snapshot, const QString& name)
{
    const auto info = fileInfo(folder.fd(), name);
    return info && snapshot.revisions.value(name) == fileRevision(*info);
}

QJsonObject resetResourceMetadata(const Folder& folder, const ResourceSnapshot& snapshot, const QJsonObject& params, QString& error)
{
    const auto ids = selectedIds(params);
    if (!ids || !folder.descriptor) {
        error = tr("Choose the installed items whose update metadata you want to reset.");
        return {};
    }
    struct stat folderInfo = {};
    if (::fstat(folder.fd(), &folderInfo) != 0 || !isCurrentFolder(folder)) {
        error = tr("The content folder changed. Select the items again.");
        return {};
    }

    auto sortedIds = *ids;
    sortedIds.sort();
    QSet<QString> seenNames;
    QList<ResourceMetadata> entries;
    QJsonArray revisions;
    for (const auto& id : sortedIds) {
        if (!resourceUnchanged(folder, snapshot, id)) {
            error = tr("The selected content changed. Select the items again.");
            return {};
        }
        revisions.append(QJsonArray{ id, snapshot.revisions.value(id) });
        for (const auto& name : { id, enabledName(id) }) {
            if (seenNames.contains(name) || !snapshot.metadata.contains(name)) {
                continue;
            }
            const QString disabled = name + g_disabledSuffix;
            if ((snapshot.revisions.contains(name) && !ids->contains(name)) ||
                (snapshot.revisions.contains(disabled) && !ids->contains(disabled))) {
                error = tr("Select both the enabled and disabled copies to reset their shared update metadata.");
                return {};
            }
            seenNames.insert(name);
            entries.append(snapshot.metadata.value(name));
        }
    }

    const auto unchanged = [&snapshot](const ResourceMetadata& entry) {
        const auto& location = snapshot.indexes[entry.index];
        const auto info = fileInfo(location.fd(), entry.filename);
        return info && fileRevision(*info) == entry.revision && isCurrentFolder(location);
    };
    for (const auto& entry : entries) {
        if (!unchanged(entry)) {
            error = tr("The selected update metadata changed. Select the items again.");
            return {};
        }
        revisions.append(QJsonArray{ snapshot.indexes[entry.index].path, entry.filename, entry.revision });
    }

    if (sortedIds.size() > 1) {
        const auto plan = QJsonDocument(QJsonArray{
                                            folder.path,
                                            QString::number(folderInfo.st_dev),
                                            QString::number(folderInfo.st_ino),
                                            revisions,
                                        })
                              .toJson(QJsonDocument::Compact);
        const auto token = QString::fromLatin1(QCryptographicHash::hash(plan, QCryptographicHash::Sha256).toHex());
        if (!params.contains("confirmationToken")) {
            return { { "metadataConfirmation", token } };
        }
        if (params.value("confirmationToken").toString() != token) {
            error = tr("The selected content or update metadata changed. Select the items again.");
            return {};
        }
    } else if (params.contains("confirmationToken")) {
        error = tr("The metadata reset selection changed. Select the items again.");
        return {};
    }

    qsizetype removed = 0;
    for (const auto& entry : entries) {
        const auto& location = snapshot.indexes[entry.index];
        if (unchanged(entry) && ::unlinkat(location.fd(), QFile::encodeName(entry.filename).constData(), 0) == 0) {
            ++removed;
        }
    }
    if (removed != entries.size()) {
        error =
            removed == 0
                ? tr("Could not reset the selected update metadata.")
                : tr("Reset %1 of %2 update metadata files. The remaining files could not be removed.").arg(removed).arg(entries.size());
        return {};
    }
    return { { "metadataRemoved", removed } };
}

QJsonObject editResources(const Folder& folder, ResourceSnapshot& snapshot, const QJsonObject& params, QString& error)
{
    const auto action = params.value("action").toString();
    const bool trash = action == "trash";
    if (!trash && (action != "enable" || !params.value("enabled").isBool())) {
        error = tr("This action is not supported for this content.");
        return {};
    }
    const auto ids = selectedIds(params);
    if (!ids || !folder.descriptor) {
        error = tr("Choose the content to edit.");
        return {};
    }
    auto& model = *snapshot.model;
    const bool enable = !trash && params.value("enabled").toBool();
    const auto operation = enable ? EnableAction::ENABLE : EnableAction::DISABLE;
    QModelIndexList selected;
    for (int row = 0; row < model.rowCount(); ++row) {
        const auto& resource = model.at(row);
        if (!ids->contains(resource.internalId())) {
            continue;
        }
        if (!trash && resource.type() == ResourceType::FOLDER) {
            break;
        }
        selected.append(model.index(row, 0));
    }
    if (selected.size() != ids->size()) {
        error = tr("The selected entry is missing, linked, or cannot be edited this way.");
        return {};
    }

    QModelIndexList affected;
    if (auto* mods = qobject_cast<ModFolderModel*>(&model)) {
        for (auto* mod : mods->allMods()) {
            if (mod->type() != ResourceType::ZIPFILE && mod->type() != ResourceType::LITEMOD) {
                continue;
            }
            const auto descriptor = openRegular(folder.fd(), mod->internalId());
            struct stat info = {};
            if (!descriptor || ::fstat(descriptor.get(), &info) != 0 || snapshot.revisions.value(mod->internalId()) != fileRevision(info)) {
                error = tr("An installed mod changed. Try the edit again.");
                return {};
            }
            ModUtils::process(*mod, descriptor.get());
        }
        mods->rebuildDependencies();
        affected = mods->getAffectedMods(selected, operation);
        affected.removeIf([&](const QModelIndex& index) {
            const auto& resource = model.at(index.row());
            return selected.contains(index) || resource.type() == ResourceType::FOLDER;
        });
    }
    if (!affected.isEmpty()) {
        QJsonArray changes;
        QJsonArray revisions;
        for (const auto& index : selected) {
            const auto id = model.at(index.row()).internalId();
            revisions.append(QJsonArray{ id, snapshot.revisions.value(id) });
        }
        std::ranges::sort(affected, [](const QModelIndex& a, const QModelIndex& b) { return a.row() < b.row(); });
        for (const auto& index : affected) {
            const auto& resource = model.at(index.row());
            const auto id = resource.internalId();
            revisions.append(QJsonArray{ id, snapshot.revisions.value(id) });
            changes.append(resource.name() == id ? id : QString("%1 (%2)").arg(resource.name(), id));
        }
        const auto plan =
            QJsonDocument(QJsonArray{ folder.path, action, enable, selected.size(), revisions }).toJson(QJsonDocument::Compact);
        const auto token = QString::fromLatin1(QCryptographicHash::hash(plan, QCryptographicHash::Sha256).toHex());
        if (params.value("confirmationToken").toString() != token || !params.value("applyRelated").isBool()) {
            return { { "confirmation", QJsonObject{ { "token", token }, { "related", changes }, { "enableRelated", enable } } } };
        }
        if (!params.value("applyRelated").toBool()) {
            affected.clear();
        }
    } else if (params.contains("confirmationToken")) {
        error = tr("The installed mods changed. Select them again.");
        return {};
    }

    QModelIndexList toggles = affected;
    if (!trash) {
        for (const auto& index : selected) {
            if (model.at(index.row()).enabled() != enable) {
                toggles.append(index);
            }
        }
    }
    for (const auto& index : toggles) {
        const auto& resource = model.at(index.row());
        const auto target = QFileInfo(resource.enabledPath(operation)).fileName();
        if (!validName(target) || fileInfo(folder.fd(), target) || !resourceUnchanged(folder, snapshot, resource.internalId())) {
            error = tr("Content with the new name already exists or the selected content changed.");
            return {};
        }
    }
    for (const auto& index : selected) {
        if (!resourceUnchanged(folder, snapshot, model.at(index.row()).internalId())) {
            error = tr("The selected content changed. Select it again.");
            return {};
        }
    }

    QList<QPair<QString, QString>> moved;
    const auto rollback = [&] {
        for (const auto& [from, to] : std::views::reverse(moved)) {
            moveNew(folder.fd(), to, folder.fd(), from);
        }
    };
    if (!model.applyResourceEnabled(toggles, operation, [&](const QString& from, const QString& to) {
            const auto source = QFileInfo(from).fileName();
            const auto target = QFileInfo(to).fileName();
            if (!resourceUnchanged(folder, snapshot, source) || !moveNew(folder.fd(), source, folder.fd(), target)) {
                return false;
            }
            moved.append({ source, target });
            return true;
        })) {
        rollback();
        error = tr("Could not change whether the selected content is enabled.");
        return {};
    }
    if (!trash && dynamic_cast<const ModFolderModel*>(&model)) {
        QJsonArray changes;
        for (const auto& [from, to] : moved) {
            changes.append(QJsonObject{ { "from", from }, { "to", to }, { "enabled", enable } });
        }
        QJsonArray filenameOrder;
        if (!moved.isEmpty()) {
            std::unique_ptr<QSortFilterProxyModel> proxy(ResourceFolderModel::createFilterProxyModel(nullptr));
            proxy->setSourceModel(&model);
            proxy->setSortCaseSensitivity(Qt::CaseInsensitive);
            proxy->sort(static_cast<int>(model.columnNames(false).indexOf("File Name")), Qt::AscendingOrder);
            for (int row = 0; row < proxy->rowCount(); ++row) {
                filenameOrder.append(model.at(proxy->mapToSource(proxy->index(row, 0)).row()).internalId());
            }
        }
        return { { "modChanges", changes }, { "filenameOrder", filenameOrder } };
    }
    if (trash) {
        bool trashed = false;
        if (!model.deleteResources(selected, [&](const Resource& resource) {
                const auto id = resource.internalId();
                if (!resourceUnchanged(folder, snapshot, id) || !trashEntry(folder, id)) {
                    return false;
                }
                trashed = true;
                const auto enabledId = enabledName(id);
                if (fileInfo(folder.fd(), enabledId) || fileInfo(folder.fd(), enabledId + g_disabledSuffix)) {
                    return true;
                }
                for (const auto& [index, entry, revision] : snapshot.metadata.value(enabledId)) {
                    const auto& metadataFolder = snapshot.indexes[index];
                    const auto info = fileInfo(metadataFolder.fd(), entry);
                    if (!info || fileRevision(*info) != revision || !trashEntry(metadataFolder, entry)) {
                        error = tr("The selected content was moved to the Trash, but its metadata could not be moved.");
                        return false;
                    }
                }
                return true;
            })) {
            if (!trashed) {
                rollback();
            }
            if (error.isEmpty()) {
                error = tr("Could not move all selected content to the Trash.");
            }
        }
    }
    return {};
}

bool existsVariant(const Folder& folder, const Section& section, const QString& name)
{
    return fileInfo(folder.fd(), name) ||
           (section.toggle && (fileInfo(folder.fd(), enabledName(name)) || fileInfo(folder.fd(), enabledName(name) + g_disabledSuffix)));
}

// Use Prism's local installer on a private batch. The instance is refreshed
// after publication, so never start a background indexer on the temporary folder.
class StagedResources final : public ResourceFolderModel {
   public:
    using ResourceFolderModel::ResourceFolderModel;
    bool update() override { return true; }
};

bool publishContent(const Folder& staged, const Folder& destination, const QString& name, bool regular)
{
#ifdef Q_OS_MACOS
    Q_UNUSED(regular);
    return moveNew(staged.fd(), name, destination.fd(), name);
#else
    // Use exclusive publication for files even on platforms without RENAME_EXCL.
    if (!regular) {
        return moveNew(staged.fd(), name, destination.fd(), name);
    }
    const auto encoded = QFile::encodeName(name);
    return ::linkat(staged.fd(), encoded.constData(), destination.fd(), encoded.constData(), 0) == 0;
#endif
}

QJsonObject addContent(MinecraftInstance* instance,
                       const Folder& destination,
                       const Section& section,
                       const QJsonObject& params,
                       QString& error)
{
    const auto paths = strings(params.value("paths"), false);
    if (!paths || !destination.descriptor) {
        error = tr("Choose one or more local files or folders.");
        return {};
    }
    const auto revision = params.value("sourceRevision");
    if (!revision.isUndefined() && (!revision.isString() || revision.toString().isEmpty() || paths->size() != 1)) {
        error = tr("Choose one resource again.");
        return {};
    }
    const Staging staging(destination);
    const auto& staged = staging.folder;
    if (!staged.descriptor) {
        error = tr("Could not stage the selected content.");
        return {};
    }

    QList<QPair<QString, bool>> names;
    std::optional<StagedResources> resources;
    if (section.toggle) {
        resources.emplace(QDir(staged.path), instance, false, false);
    }
    for (const auto& sourcePath : *paths) {
        const auto path = absolutePickerPath(sourcePath);
        const QFileInfo candidate(path);
        const auto sourceName = candidate.fileName();
        if (path.isEmpty() || !validName(sourceName) || staged.path.startsWith(path + '/')) {
            error = tr("Choose a local path outside its destination folder.");
            return {};
        }
        const auto source = openAbsolute(candidate.absolutePath(), error);
        const auto info = fileInfo(source.fd(), sourceName);
        if (!revision.isUndefined() && (!info || !isRegular(*info) || fileRevision(*info) != revision.toString())) {
            error = tr("The resource changed. Open the file again before importing it.");
            return {};
        }
        const bool zip = section.key == "worlds" && info && isRegular(*info) && sourceName.endsWith(".zip", Qt::CaseInsensitive);
        if (!info || (!zip && !allowed(section, sourceName, *info))) {
            error = tr("The selected entry is not supported or is a link.");
            return {};
        }
        const auto name = zip ? candidate.completeBaseName() : sourceName;
        if (!validName(name) || name.startsWith('.')) {
            error = tr("The selected content does not have a valid name.");
            return {};
        }
        if (existsVariant(destination, section, name) || existsVariant(staged, section, name)) {
            error = tr("The destination already contains content with this name.");
            return {};
        }
        const bool regular = !zip && isRegular(*info);
        if (zip) {
            if (revision.isUndefined()) {
                if (!stageWorldZip(source, sourceName, staged, name, error)) {
                    return {};
                }
            } else {
                const Staging input(staged);
                if (!input.folder.descriptor || !copyRegular(source, sourceName, input.folder, sourceName, &*info)) {
                    error = tr("The selected world archive changed. Open the file again.");
                    return {};
                }
                if (!stageWorldZip(input.folder, sourceName, staged, name, error)) {
                    return {};
                }
            }
        } else {
            // Only pass stable, link-free input to Prism's path-based API. Retain
            // exclusive publication and rollback for multi-file RPC requests.
            std::optional<Staging> input;
            if (resources) {
                input.emplace(staged);
            }
            const auto& target = input ? input->folder : staged;
            if (!target.descriptor ||
                !(regular ? copyRegular(source, sourceName, target, name, &*info) : copyEntry(source, sourceName, target, name))) {
                error = tr("Could not copy the selected entry. The file may have changed or may be linked.");
                return {};
            }
            if (resources && !resources->installResource(QDir(target.path).filePath(name))) {
                error = tr("Could not install the selected resource.");
                return {};
            }
        }
        if (section.key == "worlds" && !worldData(childFolder(staged, { name }, false, error))) {
            error = tr("Choose a world folder or ZIP that contains a valid level.dat.");
            return {};
        }
        names.append({ name, regular });
    }

    QList<QPair<QString, bool>> published;
    for (const auto& [name, regular] : names) {
        if (existsVariant(destination, section, name) || !publishContent(staged, destination, name, regular)) {
            for (const auto& [previous, wasRegular] : published) {
                if (wasRegular) {
                    ::unlinkat(destination.fd(), QFile::encodeName(previous).constData(), 0);
                } else {
                    moveNew(destination.fd(), previous, staged.fd(), previous);
                }
            }
            error = tr("Could not install the selected content.");
            return {};
        }
        published.append({ name, regular });
    }

    return {};
}

bool editWorld(const Folder& folder, const QJsonObject& params, bool copy, QString& error)
{
    const auto id = params.value("id").toString();
    const auto name = params.value("name").toString().trimmed();
    if (!validName(id) || id.startsWith('.') || !validName(name) || name.startsWith('.') || !folder.descriptor) {
        error = tr("Choose a world and enter a valid name.");
        return false;
    }
    const auto world = childFolder(folder, { id }, false, error);
    const auto bytes = readWorldDat(world);
    const auto renamed = bytes.isEmpty() ? QByteArray() : World::renamedLevelDat(bytes, name);
    if (renamed.isEmpty()) {
        error = tr("Could not prepare level.dat with the new world name.");
        return false;
    }
    if ((copy || id != name) && fileInfo(folder.fd(), name)) {
        error = tr("A world with this folder name already exists.");
        return false;
    }
    if (copy) {
        const Staging staging(folder);
        const auto& staged = staging.folder;
        if (!staged.descriptor || !copyEntry(folder, id, staged, name)) {
            error = tr("Could not copy the world. Linked and special files are not supported.");
            return false;
        }
        const auto copied = childFolder(staged, { name }, false, error);
        if (!copied.descriptor || !writeAtomically(copied, "level.dat", renamed) || !moveNew(staged.fd(), name, folder.fd(), name)) {
            error = tr("Could not save the copied world.");
            return false;
        }
        return true;
    }
    if (id != name && !moveNew(folder.fd(), id, folder.fd(), name)) {
        error = tr("Could not rename the world folder.");
        return false;
    }
    if (!writeAtomically(world, "level.dat", renamed)) {
        if (id != name) {
            moveNew(folder.fd(), name, folder.fd(), id);
        }
        error = tr("Could not update the world name in level.dat.");
        return false;
    }
    return true;
}

void renameScreenshot(const Folder& folder, const Section& section, const QJsonObject& params, QString& error)
{
    const auto id = params.value("id").toString();
    const auto name = params.value("name").toString().trimmed();
    const auto source = fileInfo(folder.fd(), id);
    if (!source || !allowed(section, id, *source) || !allowed(section, name, *source)) {
        error = tr("Choose a screenshot and enter a filename ending in .png, .jpg, or .jpeg.");
        return;
    }
    if (id == name) {
        return;
    }

    const auto target = fileInfo(folder.fd(), name);
    if (target) {
        if (target->st_dev != source->st_dev || target->st_ino != source->st_ino) {
            error = tr("A screenshot with this name already exists.");
            return;
        }
        // Permit case-only renames on case-insensitive filesystems.
        if (::renameat(folder.fd(), QFile::encodeName(id).constData(), folder.fd(), QFile::encodeName(name).constData()) != 0) {
            error = tr("Could not rename the screenshot.");
        }
    } else if (!moveNew(folder.fd(), id, folder.fd(), name)) {
        error = tr("Could not rename the screenshot.");
    }
}

void resetWorldIcon(const Folder& folder, const QJsonObject& params, QString& error)
{
    const auto id = params.value("id").toString();
    if (!validName(id) || id.startsWith('.')) {
        error = tr("Choose a world to reset its icon.");
        return;
    }
    const auto world = childFolder(folder, { id }, false, error);
    const auto icon = fileInfo(world.fd(), "icon.png");
    if (!worldData(world) || !icon || !isRegular(*icon) || !isCurrentFolder(world) ||
        !World(QFileInfo(world.path)).resetIcon(World::IconRemoval::Trash)) {
        error = tr("Could not move the world icon to the Trash.");
    }
}

void launchWorldTool(const Folder& folder, const QJsonObject& params, QString& error)
{
    const auto id = params.value("id").toString();
    if (!validName(id) || id.startsWith('.')) {
        error = tr("Choose a world to open with the tool.");
        return;
    }
    const auto world = childFolder(folder, { id }, false, error);
    if (!worldData(world)) {
        error = tr("The selected folder is not a readable world.");
        return;
    }

    const auto name = params.value("tool").toString();
    const auto tools = Json::toMap(APPLICATION->settings()->get("WorldTools").toString());
    if (name.isEmpty() || !tools.contains(name)) {
        error = tr("The selected world tool is no longer configured.");
        return;
    }
    QProcessEnvironment variables;
    variables.insert("WORLD_PATH", world.path);
    auto arguments = Commandline::process(tools.value(name).toString(), variables);
    if (arguments.isEmpty()) {
        error = tr("The selected world tool has an empty command.");
        return;
    }

    QProcess process;
    process.setProgram(arguments.takeFirst());
    process.setArguments(arguments);
    process.setWorkingDirectory(world.path);
    process.setStandardInputFile(QProcess::nullDevice());
    process.setStandardOutputFile(QProcess::nullDevice());
    process.setStandardErrorFile(QProcess::nullDevice());
    if (!process.startDetached()) {
        error = tr("Could not start the selected world tool.");
    }
}

void editFiles(const Folder& folder, const Section& section, const QJsonObject& params, QString& error)
{
    const auto action = params.value("action").toString();
    if (section.key == "worlds" && (action == "rename" || action == "copy")) {
        editWorld(folder, params, action == "copy", error);
        return;
    }
    if (section.key == "worlds" && action == "resetIcon") {
        resetWorldIcon(folder, params, error);
        return;
    }
    if (section.key == "worlds" && action == "launchTool") {
        launchWorldTool(folder, params, error);
        return;
    }
    if (section.key == "screenshots" && action == "rename") {
        renameScreenshot(folder, section, params, error);
        return;
    }
    if (action != "trash") {
        error = tr("This action is not supported for this content.");
        return;
    }
    const auto ids = selectedIds(params);
    if (!ids || !folder.descriptor) {
        error = tr("Choose the content to edit.");
        return;
    }
    for (const auto& id : *ids) {
        const auto info = fileInfo(folder.fd(), id);
        if (!info || !allowed(section, id, *info)) {
            error = tr("The selected entry is missing, linked, or cannot be edited this way.");
            return;
        }
        if (section.key == "worlds" && !worldData(childFolder(folder, { id }, false, error))) {
            error = tr("The selected folder is not a readable world.");
            return;
        }
    }
    for (const auto& id : *ids) {
        if (!trashEntry(folder, id)) {
            error = tr("Could not move the selected content to the Trash.");
            return;
        }
    }
}

bool logName(const QString& name, bool root)
{
    return validName(name) && !name.startsWith('.') && LogFiles::matchesName(name, root);
}

std::optional<QPair<QString, QString>> logLocation(const QString& id)
{
    const auto segments = id.split('/');
    if (segments.size() == 1 && logName(id, true)) {
        return qMakePair(QString{}, id);
    }
    if (segments.size() == 2 && !segments.front().isEmpty() && LogFiles::instanceDirectories().contains(segments.front()) &&
        logName(segments.back(), false)) {
        return qMakePair(segments.front(), segments.back());
    }
    return std::nullopt;
}

QJsonObject logs(const Folder& game, const QJsonObject& params, QString& error)
{
    const auto action = params.value("action").toString();
    const auto id = params.value("id").toString();
    if (action.isEmpty() && !params.contains("id")) {
        QJsonArray items;
        for (const auto& prefix : LogFiles::instanceDirectories()) {
            const auto folder = childFolder(game, prefix.isEmpty() ? QStringList{} : QStringList{ prefix }, false, error);
            if (!error.isEmpty()) {
                return {};
            }
            bool ok = false;
            auto names = directoryNames(folder, ok);
            if (!ok) {
                error = tr("Could not read the log folder.");
                return {};
            }
            names.sort(Qt::CaseInsensitive);
            for (const auto& name : names) {
                const auto info = fileInfo(folder.fd(), name);
                if (!info || !isRegular(*info) || !logName(name, prefix.isEmpty())) {
                    continue;
                }
                auto item = fileItem(folder, Section{}, name, *info);
                if (!prefix.isEmpty()) {
                    item.insert("id", prefix + '/' + name);
                    item.insert("detail", prefix);
                }
                items.append(item);
            }
        }
        return { { "directory", QDir(game.path).filePath("logs") }, { "items", items } };
    }
    if (action.isEmpty()) {
        const auto location = logLocation(id);
        if (!location) {
            error = tr("Choose a valid log file.");
            return {};
        }
        const auto& [prefix, name] = *location;
        const auto folder = childFolder(game, prefix.isEmpty() ? QStringList{} : QStringList{ prefix }, false, error);
        const auto descriptor = openRegular(folder.fd(), name);
        QFile file;
        if (!descriptor || !file.open(descriptor.get(), QIODevice::ReadOnly)) {
            error = tr("Could not read the selected log file.");
            return {};
        }
        QByteArray bytes;
        bool truncated = false;
        const auto readError = LogFiles::readBlocks(file, name.endsWith(".gz", Qt::CaseInsensitive), [&](const QByteArray& block) {
            const auto remaining = g_maxLogBytes - bytes.size();
            bytes.append(block.first(qMin(remaining, block.size())));
            truncated = block.size() > remaining;
            return !truncated;
        });
        if (!readError.isEmpty()) {
            error = tr("Could not read the selected log file.");
            return {};
        }
        auto text = QString::fromUtf8(bytes);
        text.removeIf([](QChar c) { return c.category() == QChar::Other_Control && c != '\n' && c != '\r' && c != '\t'; });
        return {
            { "text", text },
            { "truncated", truncated },
            { "uploadRevision", QString::fromLatin1(QCryptographicHash::hash(text.toUtf8(), QCryptographicHash::Sha256).toHex()) },
        };
    }
    const auto ids = selectedIds(params, false);
    if (action != "trash" || !ids) {
        error = tr("Choose the logs to move to the Trash.");
        return {};
    }
    std::vector<std::pair<Folder, QString>> entries;
    for (const auto& selected : *ids) {
        const auto location = logLocation(selected);
        if (!location) {
            error = tr("Choose a valid log file.");
            return {};
        }
        const auto& [prefix, name] = *location;
        auto folder = childFolder(game, prefix.isEmpty() ? QStringList{} : QStringList{ prefix }, false, error);
        const auto info = fileInfo(folder.fd(), name);
        if (!info || !isRegular(*info)) {
            error = tr("Could not find the selected log file.");
            return {};
        }
        entries.emplace_back(std::move(folder), name);
    }
    for (const auto& [folder, name] : entries) {
        if (!trashEntry(folder, name)) {
            error = tr("Could not move the selected log file to the Trash.");
            return {};
        }
    }
    return {};
}

QString serverId(const nbt::tag_list& entries, size_t index)
{
    const auto bytes = ServerList::encode(entries.at(index).as<nbt::tag_compound>());
    return QString::number(index) + ':' + QString::fromLatin1(QCryptographicHash::hash(bytes, QCryptographicHash::Sha256).toHex());
}

std::optional<size_t> serverIndex(const nbt::tag_list& entries, const QString& id)
{
    bool ok = false;
    const auto index = id.section(':', 0, 0).toULongLong(&ok);
    if (ok && index < entries.size() && id == serverId(entries, index)) {
        return index;
    }
    return std::nullopt;
}

QString serverResourcePolicy(ServerList::Server::AcceptsTextures policy)
{
    using Textures = ServerList::Server::AcceptsTextures;
    switch (policy) {
        case Textures::ASK:
            return "ask";
        case Textures::ALWAYS:
            return "always";
        case Textures::NEVER:
            return "never";
    }
    return {};
}

QJsonObject servers(const Folder& game, const QJsonObject& params, QString& error)
{
    auto document = std::make_unique<nbt::tag_compound>();
    if (fileInfo(game.fd(), "servers.dat")) {
        bool ok = false;
        bool truncated = false;
        const auto bytes = readBounded(openRegular(game.fd(), "servers.dat"), false, g_maxNbtBytes, ok, truncated);
        document = ok && !truncated ? ServerList::decode(bytes) : nullptr;
    }
    if (!document) {
        error = tr("Could not read servers.dat.");
        return {};
    }
    auto* const list = ServerList::entries(*document, true);
    if (!list) {
        error = tr("servers.dat does not contain a valid server list.");
        return {};
    }
    auto& entries = *list;
    const auto action = params.value("action").toString();
    if (action.isEmpty()) {
        QJsonArray items;
        for (size_t i = 0; i < entries.size(); ++i) {
            const ServerList::Server server(entries.at(i).as<nbt::tag_compound>());
            QJsonObject item{
                { "id", serverId(entries, i) },
                { "name", server.m_name },
                { "address", server.m_address },
                { "detail", server.m_address },
                { "resourcePolicy", serverResourcePolicy(server.m_acceptsTextures) },
                { "enabled", true },
                { "kind", "server" },
            };
            if (i < g_maxBatch) {
                const auto image = serverIcon(server.m_icon);
                if (!image.isEmpty()) {
                    item.insert("serverIcon", image);
                }
            }
            items.append(item);
        }
        return { { "directory", game.path }, { "items", items } };
    }
    if (action == "add" || action == "edit") {
        const auto name = params.value("name").toString().trimmed();
        const auto address = params.value("address").toString().trimmed();
        const auto policy = params.value("resourcePolicy");
        const auto policyName = policy.toString();
        if (name.isEmpty() || name.size() > 255 || address.isEmpty() || address.size() > 255 ||
            std::ranges::any_of(name, [](QChar c) { return c.category() == QChar::Other_Control; }) ||
            std::ranges::any_of(address, [](QChar c) { return c.isSpace() || c.category() == QChar::Other_Control; })) {
            error = tr("Enter a server name and address.");
            return {};
        }
        if (!policy.isUndefined() && policyName != "ask" && policyName != "always" && policyName != "never") {
            error = tr("Choose Ask, Always, or Never for server resource packs.");
            return {};
        }
        if (action == "add") {
            entries.emplace_back<nbt::tag_compound>();
        }
        const auto index = action == "add" ? std::optional(entries.size() - 1) : serverIndex(entries, params.value("id").toString());
        if (!index) {
            error = tr("The server list changed. Select the server again.");
            return {};
        }
        using Textures = ServerList::Server::AcceptsTextures;
        std::optional<Textures> textures;
        if (!policy.isUndefined()) {
            if (policyName == "always") {
                textures = Textures::ALWAYS;
            } else if (policyName == "never") {
                textures = Textures::NEVER;
            } else {
                textures = Textures::ASK;
            }
        }
        ServerList::Server::edit(entries.at(*index).as<nbt::tag_compound>(), name, address, textures);
    } else if (action == "move") {
        const auto index = serverIndex(entries, params.value("id").toString());
        const auto direction = params.value("direction").toString();
        if (!index || (direction != "up" && direction != "down")) {
            error = tr("Choose a server and a direction.");
            return {};
        }
        if ((direction == "up" && *index == 0) || (direction == "down" && *index + 1 == entries.size())) {
            return {};
        }
        std::swap(entries.at(*index), entries.at(direction == "up" ? *index - 1 : *index + 1));
    } else if (action == "trash") {
        const auto ids = selectedIds(params, false);
        if (!ids) {
            error = tr("Choose the servers to remove.");
            return {};
        }
        std::vector<size_t> indices;
        for (const auto& id : *ids) {
            const auto index = serverIndex(entries, id);
            if (!index) {
                error = tr("The server list changed. Select the servers again.");
                return {};
            }
            indices.push_back(*index);
        }
        std::ranges::sort(indices, std::greater<>{});
        for (const auto index : indices) {
            const auto cursor = entries.begin() + static_cast<std::ptrdiff_t>(index);
            std::rotate(cursor, cursor + 1, entries.end());
            entries.pop_back();
        }
    } else {
        error = tr("This action is not supported for servers.");
        return {};
    }
    if (!game.descriptor || !writeAtomically(game, "servers.dat", ServerList::encode(*document))) {
        error = tr("Could not save servers.dat.");
    }
    return {};
}

}  // namespace

QList<QPair<QString, QByteArray>> instanceUploadPayload(MinecraftInstance* instance, const QJsonObject& params, QString& error)
{
    const auto section = params.value("section").toString();
    if (section == "console") {
        const auto bytes = QByteArray::fromBase64(params.value("snapshot").toString().toLatin1(), QByteArray::AbortOnBase64DecodingErrors);
        if (bytes.isEmpty() || bytes.size() > 8LL * 1024 * 1024 || !bytes.isValidUtf8()) {
            error = tr("Choose a readable live console snapshot up to 8 MiB.");
            return {};
        }
        return { { QStringLiteral("console.txt"), bytes } };
    }
    if (section == "logs") {
        const auto id = params.value("id").toString();
        const auto file = instanceContent(instance, { { "section", "logs" }, { "id", id } }, error);
        if (!error.isEmpty()) {
            return {};
        }
        if (file.value("uploadRevision").toString() != params.value("uploadRevision").toString()) {
            error = tr("The archived log changed. Reload it before uploading.");
            return {};
        }
        const auto text = file.value("text").toString();
        if (text.isEmpty() || file.value("truncated").toBool()) {
            error = tr("Choose a complete, readable log to upload.");
            return {};
        }
        return { { QStringLiteral("log.txt"), text.toUtf8() } };
    }
    const auto ids = selectedIds(params);
    if (section != "screenshots" || !ids || ids->size() > 16) {
        error = tr("Select up to 16 screenshots to upload.");
        return {};
    }
    const auto source = absolutePickerPath(QFileInfo(instance->instanceRoot()).absoluteFilePath());
    const auto game = QFileInfo(instance->gameRoot()).fileName();
    const auto folder = childFolder(openAbsolute(source, error), { game, "screenshots" }, false, error);
    if (!error.isEmpty()) {
        return {};
    }
    constexpr qsizetype maxImage = 8LL * 1024 * 1024;
    qsizetype remaining = 32LL * 1024 * 1024;
    QList<QPair<QString, QByteArray>> files;
    for (const auto& id : *ids) {
        if (!ScreenShot::acceptsFilename(id, true)) {
            error = tr("Choose a PNG or JPEG screenshot.");
            return {};
        }
        bool ok = false;
        bool truncated = false;
        auto bytes = readBounded(openRegular(folder.fd(), id), false, qMin(maxImage, remaining), ok, truncated);
        if (!ok || truncated || bytes.isEmpty()) {
            error = tr("A selected screenshot could not be read or exceeds the upload size limit.");
            return {};
        }
        remaining -= bytes.size();
        QBuffer buffer(&bytes);
        if (!buffer.open(QIODevice::ReadOnly)) {
            return {};
        }
        const QImageReader image(&buffer, id.endsWith(".png", Qt::CaseInsensitive) ? "png" : "jpeg");
        if (!image.canRead() || !image.size().isValid()) {
            error = tr("A selected screenshot is not a valid PNG or JPEG image.");
            return {};
        }
        files.append({ id, std::move(bytes) });
    }
    return files;
}

void pingInstanceServers(MinecraftInstance* instance, QObject* owner, std::function<void(QJsonObject, QString)> reply)
{
    const auto jobName = QStringLiteral("Sheep server status");
    for (const auto* pending : owner->findChildren<ConcurrentTask*>(jobName, Qt::FindDirectChildrenOnly)) {
        if (pending->property("instanceId").toString() == instance->id()) {
            reply({}, tr("Server status is already being checked."));
            return;
        }
    }

    QString error;
    const auto items = instanceContent(instance, { { "section", "servers" } }, error).value("items").toArray();
    if (!error.isEmpty()) {
        reply({}, error);
        return;
    }
    if (items.isEmpty()) {
        reply({ { "statuses", QJsonObject{} } }, {});
        return;
    }

    const auto concurrency = qBound(1, APPLICATION->settings()->get("NumberOfConcurrentTasks").toInt(), 8);
    auto* batch = new ConcurrentTask(jobName, concurrency);
    batch->setParent(owner);
    batch->setProperty("instanceId", instance->id());
    const auto statuses = std::make_shared<QJsonObject>();
    for (qsizetype i = 0; i < qMin<qsizetype>(items.size(), g_maxBatch); ++i) {
        const auto item = items.at(i).toObject();
        const auto id = item.value("id").toString();
        const auto address = item.value("address").toString();
        const auto target = MinecraftTarget::parse(address, false);
        if (target.address.isEmpty() || target.address.size() > 255 || target.port == 0 ||
            std::ranges::any_of(target.address, [](QChar c) { return c.isSpace() || c.category() == QChar::Other_Control; })) {
            statuses->insert(id, QJsonObject{ { "online", false } });
            continue;
        }
        auto* task = new ServerPingTask(target.address, target.port);
        const auto collect = [statuses, id, task] {
            QJsonObject status{ { "online", task->wasSuccessful() } };
            if (task->wasSuccessful()) {
                status.insert("responseMilliseconds", task->responseMilliseconds);
                const auto players = task->statusResponse.value("players").toObject();
                const auto current = players.value("online").toInt(-1);
                const auto maximum = players.value("max").toInt(-1);
                if (current >= 0) {
                    status.insert("players", current);
                }
                if (maximum >= 0) {
                    status.insert("maximum", maximum);
                }
                constexpr auto prefix = "data:image/png;base64,";
                const auto icon = task->statusResponse.value("favicon").toString();
                if (icon.size() <= g_maxServerIconBytes * 2 && icon.startsWith(prefix)) {
                    const auto data = QByteArray::fromBase64(icon.mid(QLatin1StringView(prefix).size()).toLatin1(),
                                                             QByteArray::AbortOnBase64DecodingErrors);
                    const auto image = serverIcon(data);
                    if (!image.isEmpty()) {
                        status.insert("serverIcon", image);
                    }
                }
            }
            statuses->insert(id, status);
        };
        QObject::connect(task, &Task::succeeded, batch, collect);
        QObject::connect(task, &Task::failed, batch, collect);
        batch->addTask(Task::Ptr(task));
    }
    QObject::connect(batch, &Task::finished, batch, [batch, statuses, reply = std::move(reply), limited = items.size() > g_maxBatch] {
        batch->setObjectName({});
        batch->deleteLater();
        reply({ { "statuses", *statuses }, { "limited", limited } }, {});
    });
    batch->start();
}

namespace {
QString resourceTargetIdentity(MinecraftInstance* instance, const Folder& root, const QString& section)
{
    const auto definition = sectionFor(section);
    if (!definition || !root.descriptor || instance->isRunning() ||
        (section == "datapacks" && !instance->settings()->get("GlobalDataPacksEnabled").toBool())) {
        return {};
    }
    const auto config = fileInfo(root.fd(), "instance.cfg");
    struct stat directory = {};
    if (!config || !isRegular(*config) || ::fstat(root.fd(), &directory) != 0) {
        return {};
    }
    QString error;
    const auto game = childFolder(root, { QFileInfo(instance->gameRoot()).fileName() }, false, error);
    const auto destination =
        section == "datapacks" ? QDir(game.path).relativeFilePath(absolutePickerPath(instance->dataPacksDir())) : definition->folder;
    const auto target = childFolder(game, destination.split('/'), false, error);
    if (!error.isEmpty()) {
        return {};
    }
    QJsonArray identity{
        root.path, QString::number(directory.st_dev), QString::number(directory.st_ino), fileRevision(*config), section, target.path,
    };
    for (const auto fd : { game.fd(), target.fd() }) {
        if (fd < 0) {
            identity.append(false);
        } else {
            if (::fstat(fd, &directory) != 0) {
                return {};
            }
            identity.append(QString::number(directory.st_dev));
            identity.append(QString::number(directory.st_ino));
        }
    }
    return QString::fromLatin1(
        QCryptographicHash::hash(QJsonDocument(identity).toJson(QJsonDocument::Compact), QCryptographicHash::Sha256).toHex());
}

}  // namespace

QJsonObject instanceResourceTarget(const QJsonObject& params, QString& error)
{
    const auto path = absolutePickerPath(params.value("path").toString());
    const QFileInfo file(path);
    if (path.isEmpty() || !validName(file.fileName()) || file.fileName().startsWith('.')) {
        error = tr("Choose a supported local resource file.");
        return {};
    }

    const auto directory = openAbsolute(file.absolutePath(), error);
    const auto before = fileInfo(directory.fd(), file.fileName());
    if (!before || !isRegular(*before) || before->st_size <= 0 || before->st_size > 512LL * 1024 * 1024) {
        error = tr("The resource must be a readable local file up to 512 MiB.");
        return {};
    }
    const QTemporaryDir temporary;
    const auto suffix = file.suffix().toLower();
    if (!temporary.isValid() || (suffix != "jar" && suffix != "zip" && suffix != "litemod")) {
        error = tr("Choose a local JAR, ZIP or LiteMod file.");
        return {};
    }
    const auto staged = openAbsolute(absolutePickerPath(temporary.path()), error);
    const auto stagedName = "resource." + suffix;
    if (!staged.descriptor || !copyRegular(directory, file.fileName(), staged, stagedName, &*before)) {
        error = tr("The resource could not be read safely. Open the file again.");
        return {};
    }
    const QFileInfo stagedFile(QDir(staged.path), stagedName);
    auto type = ResourceUtils::identify(stagedFile);
    if (type == ModPlatform::ResourceType::ResourcePack || type == ModPlatform::ResourceType::DataPack) {
        const auto descriptor = openRegular(staged.fd(), stagedName);
        if (!descriptor) {
            error = tr("The resource archive could not be opened.");
            return {};
        }
        MMCZip::ArchiveReader reader(descriptor.get());
        bool data = false;
        bool assets = false;
        qsizetype count = 0;
        const auto result = reader.parse([&](MMCZip::ArchiveReader::File* entry) -> Result<> {
            if (++count > g_maxArchiveEntries || entry->isLink()) {
                return std::unexpected(tr("The pack contains too many entries or links."));
            }
            const auto path = entry->filename();
            data |= path.startsWith("data/");
            assets |= path.startsWith("assets/");
            return {};
        });
        if (!result) {
            error = result.error();
            return {};
        }
        if (data && !assets) {
            type = ModPlatform::ResourceType::DataPack;
        }
    }
    QString section;
    ModLoaderType modLoader;
    switch (type) {
        case ModPlatform::ResourceType::Mod: {
            section = "mods";
            Mod mod(stagedFile);
            const auto descriptor = openRegular(staged.fd(), stagedName);
            if (descriptor && ModUtils::process(mod, descriptor.get())) {
                modLoader = mod.details().loader;
            }
            break;
        }
        case ModPlatform::ResourceType::ResourcePack:
            section = "resourcepacks";
            break;
        case ModPlatform::ResourceType::TexturePack:
            section = "texturepacks";
            break;
        case ModPlatform::ResourceType::ShaderPack:
            section = "shaderpacks";
            break;
        case ModPlatform::ResourceType::DataPack:
            section = "datapacks";
            break;
        case ModPlatform::ResourceType::World:
            section = "worlds";
            break;
        default:
            error = tr("This file is not a supported Minecraft resource.");
            return {};
    }
    const auto after = fileInfo(directory.fd(), file.fileName());
    if (!after || fileRevision(*before) != fileRevision(*after)) {
        error = tr("The resource changed. Open the file again before importing it.");
        return {};
    }

    QJsonArray choices;
    const auto* instances = APPLICATION->instances();
    for (int i = 0; i < instances->count(); ++i) {
        auto* instance = instances->at(i);
        auto* profile = instance->getPackProfile();
        const auto version = profile->storedComponentVersion("net.minecraft");
        bool compatible = true;
        QString ignored;
        const auto root = openAbsolute(absolutePickerPath(QFileInfo(instance->instanceRoot()).absoluteFilePath()), ignored);
        const auto identity = resourceTargetIdentity(instance, root, section);
        if (type == ModPlatform::ResourceType::Mod) {
            const auto loaders = profile->getModLoaders();
            compatible = modLoader == ModLoaderType{} ? !loaders.isEmpty() : loaders.contains(modLoader);
        } else if (type == ModPlatform::ResourceType::ResourcePack || type == ModPlatform::ResourceType::TexturePack) {
            const auto traits = instance->traits();
            const bool legacy = traits.contains("texturepacks") ||
                                (traits.contains("version-incomplete") && version.startsWith("1.") && Version(version) < Version("1.6"));
            compatible = !traits.contains("no-texturepacks") && (type == ModPlatform::ResourceType::TexturePack ? legacy : !legacy);
        }
        choices.append(QJsonObject{
            { "id", instance->id() },
            { "name", instance->name() },
            { "gameVersion", version },
            { "compatible", compatible },
            { "available", !identity.isEmpty() },
            { "identity", identity },
        });
    }
    return {
        { "section", section },
        { "name", file.fileName() },
        { "resourceType", ModPlatform::ResourceTypeUtils::getName(type) },
        { "sourceRevision", fileRevision(*after) },
        { "instances", choices },
    };
}

QJsonObject instanceContent(MinecraftInstance* instance, const QJsonObject& params, QString& error)
{
    const auto section = sectionFor(params.value("section").toString());
    if (!instance || !section) {
        error = tr("Choose a supported instance content section.");
        return {};
    }
    const auto instancePath = absolutePickerPath(QFileInfo(instance->instanceRoot()).absoluteFilePath());
    const auto dataRoot = QDir::current().canonicalPath();
    if (dataRoot.isEmpty() || !instancePath.startsWith(dataRoot + '/')) {
        error = tr("The instance is outside the SheepLauncher data directory.");
        return {};
    }
    const auto instanceFolder = openAbsolute(instancePath, error);
    if (!instanceFolder.descriptor) {
        error = tr("Could not open the instance directory.");
        return {};
    }
    const auto action = params.value("action").toString();
    const bool add = action == "add";
    if (section->key == "mods" && action == "setModUpdateChannel") {
        return saveModUpdateChannel(instance, instanceFolder, params, error);
    }
    if (add && params.contains("sourceRevision")) {
        const auto identity = params.value("targetIdentity").toString();
        if (identity.isEmpty() || identity != resourceTargetIdentity(instance, instanceFolder, section->key)) {
            error = tr("The destination changed. Open the resource again and choose an instance.");
            return {};
        }
        const auto paths = params.value("paths").toArray();
        const QFileInfo source(absolutePickerPath(paths.at(0).toString()));
        const auto parent = openAbsolute(source.absolutePath(), error);
        const auto info = fileInfo(parent.fd(), source.fileName());
        if (paths.size() != 1 || !info || !isRegular(*info) || fileRevision(*info) != params.value("sourceRevision").toString()) {
            error = tr("The resource changed. Open the file again before importing it.");
            return {};
        }
    }
    const auto gameName = QFileInfo(instance->gameRoot()).fileName();
    const auto game = childFolder(instanceFolder, { gameName }, add, error);
    if (!error.isEmpty()) {
        return {};
    }

    try {
        if (section->key == "logs") {
            return logs(game, params, error);
        }
        if (section->key == "servers") {
            return servers(game, params, error);
        }
        QStringList folders{ section->folder };
        if (section->key == "datapacks") {
            const auto world = params.value("world").toString();
            if (!world.isEmpty()) {
                if (world.startsWith('.')) {
                    error = tr("Choose a readable world for these data packs.");
                    return {};
                }
                const auto target = childFolder(game, { "saves", world }, false, error);
                if (!worldData(target)) {
                    error = tr("Choose a readable world for these data packs.");
                    return {};
                }
                folders = { "saves", world, "datapacks" };
            } else {
                const auto relative = QDir(game.path).relativeFilePath(absolutePickerPath(instance->dataPacksDir()));
                folders = relative.split('/');
            }
        }
        const auto folder = childFolder(game, folders, add, error);
        if (!error.isEmpty()) {
            return {};
        }
        if (section->key == "mods" && action == "setModUpdateLock") {
            return saveModUpdateLock(instance, instanceFolder, folder, params, error);
        }
        if (add) {
            return addContent(instance, folder, *section, params, error);
        }
        if (section->toggle) {
            if (!params.contains("action") && params.value("columnsOnly").toBool()) {
                const auto model = instance->createResourceModel(section->key, QDir(folder.path), false);
                return resourceColumnPreferences(*model);
            }
            if (action == "sortResources" || action == "showResourceColumns" || action == "reorderMods") {
                const auto model = instance->createResourceModel(section->key, QDir(folder.path), false);
                if (action == "reorderMods") {
                    return saveResourceOrder(*model, instanceFolder, params, error);
                }
                return action == "sortResources" ? saveResourceSort(*model, instanceFolder, params, error)
                                                 : saveResourceVisibility(*model, instanceFolder, dataRoot, params, error);
            }
            const bool resetMetadata = action == "resetMetadata";
            const auto updateTarget = params.value("updateTarget").toString();
            auto snapshot = loadResources(instance, folder, *section, error, resetMetadata || !updateTarget.isEmpty(), updateTarget);
            if (!error.isEmpty()) {
                return {};
            }
            if (!updateTarget.isEmpty()) {
                return snapshot.updateInfo;
            }
            if (resetMetadata) {
                return resetResourceMetadata(folder, snapshot, params, error);
            }
            if (params.contains("action")) {
                return editResources(folder, snapshot, params, error);
            }
            if (params.contains("export")) {
                return exportModMetadata(folder, snapshot, params.value("export").toObject(), error);
            }
            auto result = resourceListing(folder, snapshot);
            if (result.isEmpty()) {
                error = tr("The installed resource list is too large to display. Reduce the number of files in this folder.");
                return {};
            }
            if (section->key == "mods") {
                result.insert("modUpdateChannel", modUpdateChannel(instance));
                result.insert("modUpdateChecksEnabled", !APPLICATION->settings()->get("ModMetadataDisabled").toBool());
            }
            if (section->key == "mods" || section->key == "coremods" || section->key == "nilmods") {
                QString ignored;
                result.insert("modFolders", QJsonObject{
                                                { "coremods", hasModFiles(game, "coremods") },
                                                { "nilmods", hasModFiles(game, "nilmods") },
                                            });
                const auto config = childFolder(game, { "config" }, false, ignored);
                if (config.descriptor) {
                    result.insert("configDirectory", config.path);
                }
            }
            return result;
        }
        if (params.contains("action")) {
            if (section->key == "worlds" && params.value("action").toString() == "export") {
                return exportWorld(instanceFolder, folder, params, error);
            }
            editFiles(folder, *section, params, error);
            return {};
        }
        return listing(folder, *section, error);
    } catch (const std::exception&) {
        error = tr("Could not read or save the selected Minecraft content.");
        return {};
    }
}

}  // namespace Sheep
