// SPDX-License-Identifier: GPL-3.0-only
#include "InstanceContent.h"

#include <QCoreApplication>
#include <QCryptographicHash>
#include <QDir>
#include <QFile>
#include <QFileInfo>
#include <QJsonArray>
#include <QProcess>
#include <QSet>
#include <QUuid>
#include <algorithm>
#include <archive.h>
#include <archive_entry.h>
#include <cerrno>
#include <dirent.h>
#include <fcntl.h>
#include <io/stream_reader.h>
#include <io/stream_writer.h>
#include <memory>
#include <optional>
#include <sstream>
#include <stdio.h>
#include <sys/stat.h>
#include <tag_list.h>
#include <tag_primitive.h>
#include <tag_string.h>
#include <unistd.h>
#include <utility>
#include <vector>

#include "Application.h"
#include "Commandline.h"
#include "FileSystem.h"
#include "GZip.h"
#include "Json.h"
#include "minecraft/MinecraftInstance.h"
#include "minecraft/PackProfile.h"
#include "minecraft/mod/MetadataHandler.h"
#include "minecraft/World.h"
#include "settings/SettingsObject.h"

namespace Sheep {
namespace {

constexpr int directoryFlags = O_RDONLY | O_DIRECTORY | O_CLOEXEC | O_NOFOLLOW;
constexpr int readFlags = O_RDONLY | O_CLOEXEC | O_NOFOLLOW | O_NONBLOCK;
constexpr int newFileFlags = O_WRONLY | O_CREAT | O_EXCL | O_CLOEXEC | O_NOFOLLOW;
constexpr auto disabledSuffix = ".disabled";
constexpr qsizetype maxLogBytes = 512 * 1024;
constexpr qsizetype maxNbtBytes = 16 * 1024 * 1024;
constexpr int maxBatch = 64;
constexpr int maxDirectoryDepth = 64;
constexpr int maxDownloadCandidates = 200;
constexpr int maxDownloadEntries = 20'000;
constexpr qsizetype maxArchiveEntries = 100'000;
constexpr qint64 maxExpandedWorldBytes = 16LL * 1024 * 1024 * 1024;

QString tr(const char* text)
{
    return QCoreApplication::translate("InstanceContent", text);
}

class Descriptor {
   public:
    Descriptor() = default;
    explicit Descriptor(int value) : value(value) {}
    Descriptor(const Descriptor&) = delete;
    Descriptor& operator=(const Descriptor&) = delete;
    Descriptor(Descriptor&& other) noexcept : value(other.release()) {}
    Descriptor& operator=(Descriptor&& other) noexcept
    {
        if (this != &other) {
            close();
            value = other.release();
        }
        return *this;
    }
    ~Descriptor() { close(); }
    int get() const { return value; }
    explicit operator bool() const { return value != -1; }
    int release() { return std::exchange(value, -1); }

   private:
    void close()
    {
        if (value != -1)
            ::close(value);
    }
    int value = -1;
};

struct Folder {
    QString path;
    Descriptor descriptor;
    int fd() const { return descriptor.get(); }
};

bool validName(const QString& name)
{
    return !name.isEmpty() && name != "." && name != ".." &&
           QFile::encodeName(name).size() <= 255 && !name.contains('/') && !name.contains('\\') &&
           std::none_of(name.begin(), name.end(), [](QChar c) { return c.category() == QChar::Other_Control; });
}

QString absolutePickerPath(const QString& path)
{
    if (!QDir::isAbsolutePath(path) || path.contains(QChar::Null) || path.split('/').contains(".."))
        return {};
    auto normal = QDir::cleanPath(path);
#ifdef Q_OS_MACOS
    if (normal.startsWith("/tmp/") || normal.startsWith("/var/"))
        normal.prepend("/private");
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
            int next = ::openat(folder.fd(), encoded.constData(), directoryFlags);
            if (next == -1 && errno == ENOENT && create) {
                if (::mkdirat(folder.fd(), encoded.constData(), 0700) == 0 || errno == EEXIST)
                    next = ::openat(folder.fd(), encoded.constData(), directoryFlags);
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
    return openFolders({"/", Descriptor(::open("/", directoryFlags))}, path.split('/', Qt::SkipEmptyParts), false, error);
}

Folder childFolder(const Folder& parent, const QStringList& names, bool create, QString& error)
{
    Descriptor duplicate(parent.descriptor ? ::fcntl(parent.fd(), F_DUPFD_CLOEXEC, 0) : -1);
    if (parent.descriptor && !duplicate) {
        error = tr("Could not open a content folder.");
        return {};
    }
    return openFolders({parent.path, std::move(duplicate)}, names, create, error);
}

std::optional<struct stat> fileInfo(int folder, const QString& name)
{
    if (folder == -1 || !validName(name))
        return std::nullopt;
    struct stat info {};
    if (::fstatat(folder, QFile::encodeName(name).constData(), &info, AT_SYMLINK_NOFOLLOW) != 0)
        return std::nullopt;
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
        .arg(info.st_dev).arg(info.st_ino).arg(info.st_size)
        .arg(modified.tv_sec).arg(modified.tv_nsec).arg(changed.tv_sec).arg(changed.tv_nsec);
}

Descriptor openRegular(int folder, const QString& name)
{
    if (folder == -1 || !validName(name))
        return Descriptor();
    Descriptor file(::openat(folder, QFile::encodeName(name).constData(), readFlags));
    struct stat info {};
    if (!file || ::fstat(file.get(), &info) != 0 || !isRegular(info))
        return Descriptor();
    return file;
}

QStringList directoryNames(const Folder& folder, bool& ok, qsizetype limit = 0)
{
    QStringList names;
    ok = true;
    if (!folder.descriptor)
        return names;
    Descriptor scan(::openat(folder.fd(), ".", directoryFlags));
    std::unique_ptr<DIR, decltype(&::closedir)> directory(scan ? ::fdopendir(scan.get()) : nullptr, ::closedir);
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
        const auto name = QFile::decodeName(entry->d_name);
        if (name != "." && name != "..") {
            names.append(name);
            if (limit && names.size() == limit)
                break;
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
    return !fileInfo(destination, to) && ::renameat(source, fromName.constData(), destination, toName.constData()) == 0;
#endif
}

bool writeNew(int destination, const QString& name, const QByteArray& bytes)
{
    Descriptor descriptor(::openat(destination, QFile::encodeName(name).constData(), newFileFlags, 0600));
    QFile out;
    return descriptor && out.open(descriptor.get(), QIODevice::WriteOnly) && out.write(bytes) == bytes.size() && out.flush();
}

bool writeAtomically(const Folder& folder, const QString& name, const QByteArray& bytes)
{
    const auto temporary = ".sheep-content-" + QUuid::createUuid().toString(QUuid::Id128);
    if (writeNew(folder.fd(), temporary, bytes) &&
        ::renameat(folder.fd(), QFile::encodeName(temporary).constData(), folder.fd(), QFile::encodeName(name).constData()) == 0)
        return true;
    ::unlinkat(folder.fd(), QFile::encodeName(temporary).constData(), 0);
    return false;
}

QByteArray readBounded(Descriptor descriptor, bool gzip, qsizetype limit, bool& ok, bool& truncated)
{
    QByteArray data;
    ok = false;
    truncated = false;
    QFile file;
    if (!descriptor || !file.open(descriptor.get(), QIODevice::ReadOnly))
        return data;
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
        if (truncated)
            data.truncate(limit);
    }
    return data;
}

std::unique_ptr<nbt::tag_compound> readNbt(const Folder& folder, const QString& name, bool gzip)
{
    bool ok, truncated;
    const auto bytes = readBounded(openRegular(folder.fd(), name), gzip, maxNbtBytes, ok, truncated);
    if (!ok || truncated)
        return {};
    try {
        std::istringstream stream(bytes.toStdString());
        auto [name, tag] = nbt::io::read_compound(stream);
        return name.empty() ? std::move(tag) : nullptr;
    } catch (const std::exception&) {
        return {};
    }
}

QByteArray encodeNbt(const nbt::tag_compound& root)
{
    std::ostringstream stream;
    nbt::io::write_tag("", root, stream);
    return QByteArray::fromStdString(stream.str());
}

const nbt::tag_compound* compoundAt(const nbt::tag_compound& root, const char* key)
{
    return root.has_key(key, nbt::tag_type::Compound) ? &root.at(key).as<nbt::tag_compound>() : nullptr;
}

QString stringAt(const nbt::tag_compound& root, const char* key)
{
    return root.has_key(key, nbt::tag_type::String) ? QString::fromUtf8(root.at(key).as<nbt::tag_string>().get()) : QString{};
}

std::optional<qint64> longAt(const nbt::tag_compound& root, const char* key)
{
    if (!root.has_key(key, nbt::tag_type::Long))
        return std::nullopt;
    return root.at(key).as<nbt::tag_long>().get();
}

std::unique_ptr<nbt::tag_compound> worldData(const Folder& world)
{
    auto root = readNbt(world, "level.dat", true);
    return root && compoundAt(*root, "Data") ? std::move(root) : nullptr;
}

QJsonObject describeWorld(const Folder& world, const nbt::tag_compound& root)
{
    const auto& data = *compoundAt(root, "Data");
    QJsonObject result;
    const auto name = stringAt(data, "LevelName");
    if (!name.isEmpty())
        result.insert("name", name);
    if (const auto icon = fileInfo(world.fd(), "icon.png"); icon && isRegular(*icon))
        result.insert("iconPath", QDir(world.path).filePath("icon.png"));
    if (const auto lastPlayed = longAt(data, "LastPlayed"))
        result.insert("lastPlayed", *lastPlayed);
    if (data.has_key("GameType", nbt::tag_type::Int))
        result.insert("detail", GameType(data.at("GameType").as<nbt::tag_int>().get()).toLogString());
    const auto* generation = compoundAt(data, "WorldGenSettings");
    auto seed = generation ? longAt(*generation, "seed") : std::nullopt;
    if (!seed)
        seed = longAt(data, "RandomSeed");
    if (!seed) {
        QString ignored;
        auto folder = childFolder(world, {"data", "minecraft"}, false, ignored);
        if (const auto settings = readNbt(folder, "world_gen_settings.dat", true)) {
            if (const auto* split = compoundAt(*settings, "data"))
                seed = longAt(*split, "seed");
        }
    }
    if (seed)
        result.insert("seed", QString::number(*seed));
    return result;
}

bool changeWorldName(const Folder& world, nbt::tag_compound& root, const QString& name)
{
    try {
        root.at("Data").as<nbt::tag_compound>().put("LevelName", name.toUtf8().toStdString());
        QByteArray compressed;
        return GZip::zip(encodeNbt(root), compressed) && writeAtomically(world, "level.dat", compressed);
    } catch (const std::exception&) {
        return false;
    }
}

bool copyRegular(const Folder& source, const QString& from, const Folder& destination, const QString& to,
                 const struct stat* expected = nullptr)
{
    const auto input = openRegular(source.fd(), from);
    struct stat before {}, after {};
    if (!input || (expected && (::fstat(input.get(), &before) != 0 || fileRevision(before) != fileRevision(*expected))))
        return false;
    const Descriptor output(::openat(destination.fd(), QFile::encodeName(to).constData(), newFileFlags, 0600));
    QFile reader, writer;
    if (!output || !reader.open(input.get(), QIODevice::ReadOnly) || !writer.open(output.get(), QIODevice::WriteOnly))
        return false;
    while (!reader.atEnd()) {
        const auto bytes = reader.read(64 * 1024);
        if (bytes.isEmpty() || writer.write(bytes) != bytes.size())
            return false;
    }
    return reader.error() == QFileDevice::NoError && writer.flush() &&
           (!expected || (::fstat(input.get(), &after) == 0 && fileRevision(after) == fileRevision(*expected)));
}

bool copyEntry(const Folder& source, const QString& from, const Folder& destination, const QString& to, int depth = 0)
{
    const auto info = fileInfo(source.fd(), from);
    if (!info || !validName(to) || depth >= maxDirectoryDepth)
        return false;
    if (S_ISDIR(info->st_mode)) {
        QString error;
        const auto original = childFolder(source, {from}, false, error);
        if (!original.descriptor || ::mkdirat(destination.fd(), QFile::encodeName(to).constData(), 0700) != 0)
            return false;
        const auto target = childFolder(destination, {to}, false, error);
        bool ok;
        const auto names = directoryNames(original, ok);
        return target.descriptor && ok && std::all_of(names.begin(), names.end(), [&](const QString& name) {
            return copyEntry(original, name, target, name, depth + 1);
        });
    }
    return copyRegular(source, from, destination, to);
}

void removeStagedFiles(const Folder& folder, int depth = 0)
{
    if (depth >= maxDirectoryDepth)
        return;
    bool ok;
    const auto names = directoryNames(folder, ok);
    for (const auto& name : names) {
        const auto info = fileInfo(folder.fd(), name);
        if (!info)
            continue;
        const auto directory = S_ISDIR(info->st_mode);
        if (directory) {
            QString ignored;
            removeStagedFiles(childFolder(folder, {name}, false, ignored), depth + 1);
        }
        ::unlinkat(folder.fd(), QFile::encodeName(name).constData(), directory ? AT_REMOVEDIR : 0);
    }
}

class Staging {
   public:
    explicit Staging(const Folder& parent) : parent(parent)
    {
        const auto candidate = ".sheep-content-" + QUuid::createUuid().toString(QUuid::Id128);
        if (::mkdirat(parent.fd(), QFile::encodeName(candidate).constData(), 0700) != 0)
            return;
        name = candidate;
        QString ignored;
        folder = childFolder(parent, {name}, false, ignored);
    }

    ~Staging()
    {
        if (name.isEmpty())
            return;
        removeStagedFiles(folder);
        ::unlinkat(parent.fd(), QFile::encodeName(name).constData(), AT_REMOVEDIR);
    }

    Folder folder;

   private:
    const Folder& parent;
    QString name;
};

bool extractWorldZip(Descriptor input, const Folder& target, QString& error)
{
    std::unique_ptr<struct archive, decltype(&archive_read_free)> reader(archive_read_new(), archive_read_free);
    if (!input || !reader || archive_read_support_format_zip(reader.get()) != ARCHIVE_OK ||
        archive_read_open_fd(reader.get(), input.get(), 64 * 1024) != ARCHIVE_OK) {
        error = tr("Could not open the world ZIP file.");
        return false;
    }
    struct archive_entry* entry = nullptr;
    qsizetype count = 0;
    qint64 expanded = 0;
    int status;
    while ((status = archive_read_next_header(reader.get(), &entry)) == ARCHIVE_OK) {
        const auto type = archive_entry_filetype(entry);
        if (++count > maxArchiveEntries || archive_entry_hardlink(entry) || archive_entry_symlink(entry) ||
            (type != AE_IFREG && type != AE_IFDIR)) {
            error = tr("The world ZIP contains too many entries, links, or unsupported files.");
            return false;
        }
        const auto* entryPath = archive_entry_pathname_utf8(entry);
        if (!entryPath)
            entryPath = archive_entry_pathname(entry);
        auto path = QString::fromUtf8(entryPath);
        while (path.startsWith("./"))
            path.remove(0, 2);
        if (type == AE_IFDIR && path.endsWith('/'))
            path.chop(1);
        if (type == AE_IFDIR && path.isEmpty() && entryPath && QByteArray(entryPath) == "./")
            continue;
        auto components = path.split('/');
        if (components.size() >= maxDirectoryDepth - 2 ||
            std::any_of(components.begin(), components.end(), [](const QString& name) { return !validName(name); })) {
            error = tr("The world ZIP contains an invalid path.");
            return false;
        }
        const auto name = type == AE_IFREG ? components.takeLast() : QString{};
        const auto folder = childFolder(target, components, true, error);
        if (!folder.descriptor)
            return false;
        if (type == AE_IFDIR)
            continue;

        const Descriptor descriptor(::openat(folder.fd(), QFile::encodeName(name).constData(), newFileFlags, 0600));
        QFile file;
        if (!descriptor || !file.open(descriptor.get(), QIODevice::WriteOnly)) {
            error = tr("Could not stage a file from the world ZIP.");
            return false;
        }
        char buffer[64 * 1024];
        for (;;) {
            const auto size = archive_read_data(reader.get(), buffer, sizeof(buffer));
            if (size == 0)
                break;
            if (size < 0 || size > maxExpandedWorldBytes - expanded || file.write(buffer, size) != size) {
                error = tr("The world ZIP could not be read or exceeds the size limit.");
                return false;
            }
            expanded += size;
        }
        if (!file.flush()) {
            error = tr("Could not save a file from the world ZIP.");
            return false;
        }
    }
    if (status != ARCHIVE_EOF) {
        error = tr("Could not read the world ZIP file.");
        return false;
    }
    return true;
}

bool stageWorldZip(const Folder& source, const QString& archiveName, const Folder& destination, const QString& name, QString& error)
{
    const Staging extraction(destination);
    const auto unpacked = childFolder(extraction.folder, {"unpacked"}, true, error);
    if (!unpacked.descriptor) {
        error = tr("Could not stage the world ZIP file.");
        return false;
    }
    if (!extractWorldZip(openRegular(source.fd(), archiveName), unpacked, error))
        return false;
    if (worldData(unpacked)) {
        if (moveNew(extraction.folder.fd(), "unpacked", destination.fd(), name))
            return true;
    } else {
        QString world;
        bool ok;
        const auto names = directoryNames(unpacked, ok);
        for (const auto& entry : names) {
            const auto info = fileInfo(unpacked.fd(), entry);
            if (!info || !S_ISDIR(info->st_mode) || entry.startsWith('.') || entry == "__MACOSX")
                continue;
            QString ignored;
            if (worldData(childFolder(unpacked, {entry}, false, ignored))) {
                if (!world.isEmpty()) {
                    error = tr("The ZIP contains more than one Minecraft world.");
                    return false;
                }
                world = entry;
            }
        }
        if (ok && !world.isEmpty() && moveNew(unpacked.fd(), world, destination.fd(), name))
            return true;
    }
    error = tr("Could not find and install a world with a valid level.dat in the ZIP.");
    return false;
}

bool writeZipFile(struct archive* writer, const Folder& folder, const QString& name, const QString& path, qint64& expanded)
{
    const auto descriptor = openRegular(folder.fd(), name);
    struct stat info {};
    if (!descriptor || ::fstat(descriptor.get(), &info) != 0 || info.st_size > maxExpandedWorldBytes - expanded)
        return false;

    std::unique_ptr<struct archive_entry, decltype(&archive_entry_free)> entry(archive_entry_new(), archive_entry_free);
    if (!entry)
        return false;
    archive_entry_set_pathname_utf8(entry.get(), path.toUtf8().constData());
    archive_entry_set_filetype(entry.get(), AE_IFREG);
    archive_entry_set_perm(entry.get(), 0600);
    archive_entry_set_size(entry.get(), info.st_size);
    archive_entry_set_mtime(entry.get(), info.st_mtime, 0);
    QFile file;
    if (!file.open(descriptor.get(), QIODevice::ReadOnly) || archive_write_header(writer, entry.get()) != ARCHIVE_OK)
        return false;
    qint64 remaining = info.st_size;
    while (remaining > 0) {
        const auto bytes = file.read(qMin<qint64>(remaining, 64 * 1024));
        if (bytes.isEmpty() || archive_write_data(writer, bytes.constData(), bytes.size()) != bytes.size())
            return false;
        remaining -= bytes.size();
    }
    expanded += info.st_size;
    return archive_write_finish_entry(writer) == ARCHIVE_OK;
}

bool writeZipTree(struct archive* writer, const Folder& folder, const QString& path, qsizetype& count, qint64& expanded, int depth = 0)
{
    if (!folder.descriptor || ++count > maxArchiveEntries || depth >= maxDirectoryDepth - 3)
        return false;
    std::unique_ptr<struct archive_entry, decltype(&archive_entry_free)> entry(archive_entry_new(), archive_entry_free);
    if (!entry)
        return false;
    archive_entry_set_pathname_utf8(entry.get(), (path + '/').toUtf8().constData());
    archive_entry_set_filetype(entry.get(), AE_IFDIR);
    archive_entry_set_perm(entry.get(), 0700);
    archive_entry_set_size(entry.get(), 0);
    if (archive_write_header(writer, entry.get()) != ARCHIVE_OK || archive_write_finish_entry(writer) != ARCHIVE_OK)
        return false;

    bool ok;
    const auto names = directoryNames(folder, ok);
    if (!ok)
        return false;
    for (const auto& name : names) {
        if (depth == 0 && name == "session.lock")
            continue;
        const auto info = fileInfo(folder.fd(), name);
        if (!info)
            return false;
        const auto relative = path + '/' + name;
        if (S_ISDIR(info->st_mode)) {
            QString ignored;
            const auto child = childFolder(folder, {name}, false, ignored);
            if (!writeZipTree(writer, child, relative, count, expanded, depth + 1))
                return false;
        } else if (++count > maxArchiveEntries || !writeZipFile(writer, folder, name, relative, expanded)) {
            return false;
        }
    }
    return true;
}

bool packWorldZip(const Folder& world, const QString& worldName, const Folder& staging, const QString& name)
{
    const Descriptor destination(::openat(staging.fd(), QFile::encodeName(name).constData(), newFileFlags, 0600));
    std::unique_ptr<struct archive, decltype(&archive_write_free)> writer(archive_write_new(), archive_write_free);
    if (!destination || !writer || archive_write_set_format_zip(writer.get()) != ARCHIVE_OK ||
        archive_write_set_options(writer.get(), "hdrcharset=UTF-8") != ARCHIVE_OK ||
        archive_write_open_fd(writer.get(), destination.get()) != ARCHIVE_OK)
        return false;
    qsizetype count = 0;
    qint64 expanded = 0;
    return writeZipTree(writer.get(), world, worldName, count, expanded) && archive_write_close(writer.get()) == ARCHIVE_OK;
}

QJsonObject exportWorld(const Folder& instance, const Folder& worlds, const QJsonObject& params, QString& error)
{
    const auto id = params.value("id").toString();
    const auto name = id + ".zip";
    if (!validName(id) || id.startsWith('.') || !validName(name)) {
        error = tr("Choose a world to export.");
        return {};
    }
    const auto world = childFolder(worlds, {id}, false, error);
    if (!worldData(world)) {
        error = tr("Could not read level.dat for this world.");
        return {};
    }
    const auto exports = childFolder(instance, {"exports"}, true, error);
    if (!exports.descriptor)
        return {};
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
    return {{"path", QDir(exports.path).filePath(name)}};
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
    if (kind == "mods" || kind == "coremods" || kind == "nilmods")
        return Section{kind, kind, {".jar", ".zip", ".litemod", ".nilmod"}, true, true};
    if (kind == "resourcepacks" || kind == "texturepacks" || kind == "shaderpacks" || kind == "datapacks")
        return Section{kind, kind, {".zip"}, true, true};
    if (kind == "worlds")
        return Section{kind, "saves", {}, true};
    if (kind == "screenshots")
        return Section{kind, kind, {".png", ".jpg", ".jpeg"}};
    if (kind == "logs" || kind == "servers")
        return Section{kind, "", {}};
    return std::nullopt;
}

bool disabled(const QString& name)
{
    return name.endsWith(disabledSuffix);
}

QString enabledName(QString name)
{
    if (disabled(name))
        name.chop(qstrlen(disabledSuffix));
    return name;
}

bool allowed(const Section& section, const QString& id, const struct stat& info)
{
    if (!validName(id) || id.startsWith('.'))
        return false;
    if (S_ISDIR(info.st_mode))
        return section.folders;
    if (!isRegular(info))
        return false;
    const auto name = section.toggle ? enabledName(id) : id;
    return std::any_of(section.suffixes.begin(), section.suffixes.end(), [&](const auto& suffix) {
        return name.endsWith(suffix, Qt::CaseInsensitive);
    });
}

QJsonObject fileItem(const Folder& folder, const Section& section, const QString& id, const struct stat& info)
{
    const auto canToggle = section.toggle && isRegular(info);
    return {{"id", id}, {"name", canToggle ? enabledName(id) : id}, {"path", QDir(folder.path).filePath(id)},
            {"enabled", !canToggle || !disabled(id)}, {"canToggle", canToggle},
            {"kind", S_ISDIR(info.st_mode) ? "directory" : "file"},
            {"size", qint64(info.st_size)}, {"modified", qint64(info.st_mtime) * 1000}};
}

// Apply the same version check as Resource::updateIssues without starting
// a Qt folder model (which would also clean up metadata while listing).
void annotateModIssues(const Folder& folder, const MinecraftInstance* instance, QJsonObject& result)
{
    const auto settings = APPLICATION->settings();
    if (!settings->get("ShowModIncompat").toBool() || settings->get("ModMetadataDisabled").toBool())
        return;
    const auto version = instance->getPackProfile()->storedComponentVersion("net.minecraft");
    if (version.isEmpty())
        return;
    QString ignored;
    const auto index = childFolder(folder, {".index"}, false, ignored);
    if (!index.descriptor)
        return;
    QHash<QString, bool> compatible;
    bool ok;
    for (const auto& entry : directoryNames(index, ok)) {
        if (!entry.endsWith(".pw.toml"))
            continue;
        const auto info = fileInfo(index.fd(), entry);
        if (!info || !isRegular(*info) || info->st_size > 1024 * 1024)
            continue;
        const auto metadata = Metadata::get(QDir(index.path), entry);
        if (metadata.isValid() && !metadata.mcVersions.isEmpty() && validName(metadata.filename)) {
            // A compatible entry takes precedence if an old index was left behind.
            compatible[metadata.filename] |= metadata.mcVersions.contains(version);
        }
    }
    if (compatible.isEmpty())
        return;
    auto items = result.value("items").toArray();
    for (qsizetype i = 0; i < items.size(); ++i) {
        auto item = items[i].toObject();
        if (item.value("canToggle").toBool() && !compatible.value(item.value("name").toString(), true)) {
            item.insert("detail", tr("Not marked compatible with Minecraft %1").arg(version));
            items[i] = item;
        }
    }
    result.insert("items", items);
}

QJsonObject listing(const Folder& folder, const Section& section, QString& error)
{
    QJsonArray items;
    bool ok;
    auto names = directoryNames(folder, ok);
    if (!ok) {
        error = tr("Could not read the content folder.");
        return {};
    }
    names.sort(Qt::CaseInsensitive);
    for (const auto& id : names) {
        const auto info = fileInfo(folder.fd(), id);
        if (!info || !allowed(section, id, *info))
            continue;
        auto item = fileItem(folder, section, id, *info);
        if (section.key == "worlds") {
            QString ignored;
            const auto world = childFolder(folder, {id}, false, ignored);
            const auto root = worldData(world);
            if (!root)
                continue;
            const auto metadata = describeWorld(world, *root);
            for (auto it = metadata.begin(); it != metadata.end(); ++it)
                item.insert(it.key(), it.value());
        }
        items.append(item);
    }
    return {{"directory", folder.path}, {"items", items}};
}

std::optional<QStringList> strings(const QJsonValue& value, bool names)
{
    if (!value.isArray() || value.toArray().isEmpty() || value.toArray().size() > maxBatch)
        return std::nullopt;
    QStringList result;
    for (const auto& item : value.toArray()) {
        const auto string = item.toString();
        if ((names && !validName(string)) || string.isEmpty() || result.contains(string))
            return std::nullopt;
        result.append(string);
    }
    return result;
}

bool trashEntry(const Folder& folder, const QString& name)
{
    // Prism's Trash API needs a path to retain the item's original location.
    // Revalidate that it still names the same directory as our open descriptor.
    QString ignored;
    const auto current = openAbsolute(folder.path, ignored);
    struct stat expected {}, actual {};
    const auto info = fileInfo(folder.fd(), name);
    return info && (isRegular(*info) || S_ISDIR(info->st_mode)) && current.descriptor &&
           ::fstat(folder.fd(), &expected) == 0 && ::fstat(current.fd(), &actual) == 0 &&
           expected.st_dev == actual.st_dev && expected.st_ino == actual.st_ino &&
           FS::trash(QDir(folder.path).filePath(name));
}

std::optional<QStringList> selectedIds(const QJsonObject& params, bool names = true)
{
    return strings(params.contains("ids") ? params.value("ids") : QJsonValue(QJsonArray{params.value("id")}), names);
}

bool existsVariant(const Folder& folder, const Section& section, const QString& name)
{
    return fileInfo(folder.fd(), name) || (section.toggle &&
           (fileInfo(folder.fd(), enabledName(name)) || fileInfo(folder.fd(), enabledName(name) + disabledSuffix)));
}

bool isModSection(const Section& section)
{
    return section.key == "mods" || section.key == "coremods" || section.key == "nilmods";
}

struct DownloadsFolder {
    QString path;
    bool recursive;
    bool move;
};

DownloadsFolder downloadsFolder()
{
    auto* settings = APPLICATION->settings();
    const auto value = settings->get("DownloadsDir").toString();
    const auto path = value.isEmpty() ? QString{} : absolutePickerPath(QDir::current().absoluteFilePath(value));
    return {path == "/" ? QString{} : path,
            settings->get("DownloadsDirWatchRecursive").toBool(), settings->get("MoveModsFromDownloadsDir").toBool()};
}

bool downloadCandidate(const Section& section, const QString& name, const struct stat& info)
{
    return info.st_size > 0 && isRegular(info) && allowed(section, name, info);
}

bool insideFolder(const QString& path, const QString& root)
{
    return !root.isEmpty() && (path == root || path.startsWith(root + '/'));
}

bool inInstanceTree(QString path)
{
    while (!path.isEmpty() && path != "/") {
        if (QFileInfo::exists(QDir(path).filePath("instance.cfg")))
            return true;
        path = QFileInfo(path).absolutePath();
    }
    return false;
}

struct DownloadCandidate {
    QString path;
    QString revision;
    qint64 modified;
};

void scanDownloads(const Folder& folder, const QString& relative, const Folder& destination, const Section& section,
                   bool recursive, int depth, int& remaining, QList<DownloadCandidate>& candidates)
{
    if (!remaining || !folder.descriptor || insideFolder(folder.path, destination.path) || fileInfo(folder.fd(), "instance.cfg"))
        return;
    bool ok;
    const auto names = directoryNames(folder, ok, remaining);
    for (const auto& name : names) {
        if (remaining == 0)
            return;
        --remaining;
        if (!validName(name) || name.startsWith('.'))
            continue;
        const auto info = fileInfo(folder.fd(), name);
        if (!info)
            continue;
        const auto path = relative.isEmpty() ? name : relative + '/' + name;
        if (S_ISDIR(info->st_mode) && recursive && depth + 1 < maxDirectoryDepth) {
            QString ignored;
            scanDownloads(childFolder(folder, {name}, false, ignored), path, destination, section,
                          recursive, depth + 1, remaining, candidates);
        } else if (downloadCandidate(section, name, *info) && !existsVariant(destination, section, name)) {
            candidates.append({path, fileRevision(*info), info->st_mtime});
        }
    }
}

QJsonObject listDownloads(const Folder& destination, const Section& section, QString& error)
{
    const auto settings = downloadsFolder();
    if (settings.path.isEmpty())
        return {{"items", QJsonArray{}}, {"move", settings.move}};
    const auto folder = openAbsolute(settings.path, error);
    if (!error.isEmpty())
        return {};
    QList<DownloadCandidate> candidates;
    int remaining = maxDownloadEntries;
    if (!inInstanceTree(folder.path))
        scanDownloads(folder, {}, destination, section, settings.recursive, 0, remaining, candidates);
    std::sort(candidates.begin(), candidates.end(), [](const auto& left, const auto& right) {
        return left.modified != right.modified ? left.modified > right.modified : left.path < right.path;
    });
    QJsonArray items;
    for (const auto& entry : std::as_const(candidates)) {
        if (items.size() >= maxDownloadCandidates)
            break;
        items.append(QJsonObject{{"path", entry.path}, {"revision", entry.revision}});
    }
    return {{"directory", folder.path}, {"items", items}, {"move", settings.move},
            {"limited", remaining == 0 || candidates.size() > maxDownloadCandidates}};
}

struct SourceToRemove {
    Folder folder;
    QString name;
    struct stat expected;

    bool remove() const
    {
        QString ignored;
        const auto reopened = openAbsolute(folder.path, ignored);
        struct stat directory {}, expectedDirectory {};
        const auto current = fileInfo(folder.fd(), name);
        return reopened.descriptor && ::fstat(reopened.fd(), &directory) == 0 &&
               ::fstat(folder.fd(), &expectedDirectory) == 0 && directory.st_dev == expectedDirectory.st_dev &&
               directory.st_ino == expectedDirectory.st_ino && current && isRegular(*current) && fileRevision(*current) == fileRevision(expected) &&
               ::unlinkat(folder.fd(), QFile::encodeName(name).constData(), 0) == 0;
    }
};

bool publishContent(const Folder& staged, const Folder& destination, const QString& name, bool regular)
{
#ifdef Q_OS_MACOS
    Q_UNUSED(regular);
    return moveNew(staged.fd(), name, destination.fd(), name);
#else
    // Use exclusive publication for files even on platforms without RENAME_EXCL.
    if (!regular)
        return moveNew(staged.fd(), name, destination.fd(), name);
    const auto encoded = QFile::encodeName(name);
    return ::linkat(staged.fd(), encoded.constData(), destination.fd(), encoded.constData(), 0) == 0;
#endif
}

QJsonObject addContent(const Folder& destination, const Section& section, const QJsonObject& params, QString& error)
{
    const auto fromDownloads = params.value("action").toString() == "importDownload";
    const auto settings = downloadsFolder();
    auto paths = strings(params.value("paths"), false);
    if (fromDownloads) {
        const auto relative = params.value("downloadPath").toString();
        const auto parts = relative.split('/');
        if (section.key != "mods" || settings.path.isEmpty() || params.value("downloadDirectory").toString() != settings.path ||
            !params.value("move").isBool() || params.value("move").toBool() != settings.move ||
            (parts.size() > 1 && !settings.recursive) || parts.size() > maxDirectoryDepth ||
            std::any_of(parts.begin(), parts.end(), [](const QString& name) { return !validName(name) || name.startsWith('.'); })) {
            error = tr("The Downloads settings or file path changed. Select the file again.");
            return {};
        }
        paths = QStringList{QDir(settings.path).filePath(relative)};
    }
    if (!paths || !destination.descriptor) {
        error = tr("Choose one or more local files or folders.");
        return {};
    }
    const Staging staging(destination);
    const auto& staged = staging.folder;
    if (!staged.descriptor) {
        error = tr("Could not stage the selected content.");
        return {};
    }

    QList<QPair<QString, bool>> names;
    std::vector<SourceToRemove> originals;
    for (const auto& sourcePath : *paths) {
        const auto path = absolutePickerPath(sourcePath);
        const QFileInfo candidate(path);
        const auto sourceName = candidate.fileName();
        if (path.isEmpty() || !validName(sourceName) || staged.path.startsWith(path + '/')) {
            error = tr("Choose a local path outside its destination folder.");
            return {};
        }
        auto source = openAbsolute(candidate.absolutePath(), error);
        const auto info = fileInfo(source.fd(), sourceName);
        const bool zip = section.key == "worlds" && info && isRegular(*info) && sourceName.endsWith(".zip", Qt::CaseInsensitive);
        if (!info || (!zip && !allowed(section, sourceName, *info))) {
            error = tr("The selected entry is not supported or is a link.");
            return {};
        }
        const bool download = isModSection(section) && isRegular(*info) && insideFolder(source.path, settings.path) &&
                              !insideFolder(source.path, destination.path) && !inInstanceTree(source.path);
        if (fromDownloads && (!download || !downloadCandidate(section, sourceName, *info) ||
                              params.value("revision").toString() != fileRevision(*info))) {
            error = tr("The downloaded file changed or is no longer available. Select it again.");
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
            if (!stageWorldZip(source, sourceName, staged, name, error))
                return {};
        } else if (!(regular ? copyRegular(source, sourceName, staged, name, &*info)
                             : copyEntry(source, sourceName, staged, name))) {
            error = tr("Could not copy the selected entry. The file may have changed or may be linked.");
            return {};
        }
        if (section.key == "worlds" && !worldData(childFolder(staged, {name}, false, error))) {
            error = tr("Choose a world folder or ZIP that contains a valid level.dat.");
            return {};
        }
        names.append({name, regular});
        if (download && settings.move)
            originals.push_back({std::move(source), sourceName, *info});
    }

    QList<QPair<QString, bool>> published;
    for (const auto& [name, regular] : names) {
        if (existsVariant(destination, section, name) || !publishContent(staged, destination, name, regular)) {
            for (const auto& [previous, wasRegular] : published) {
                if (wasRegular)
                    ::unlinkat(destination.fd(), QFile::encodeName(previous).constData(), 0);
                else
                    moveNew(destination.fd(), previous, staged.fd(), previous);
            }
            error = tr("Could not install the selected content.");
            return {};
        }
        published.append({name, regular});
    }

    QStringList kept;
    for (const auto& original : originals) {
        if (!original.remove())
            kept.append(original.name);
    }
    if (!kept.isEmpty())
        return {{"warning", tr("Imported successfully, but could not remove the original files: %1").arg(kept.join(", "))}};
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
    const auto world = childFolder(folder, {id}, false, error);
    auto root = worldData(world);
    if (!root) {
        error = tr("Could not read level.dat for this world.");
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
        const auto copied = childFolder(staged, {name}, false, error);
        if (!copied.descriptor || !changeWorldName(copied, *root, name) || !moveNew(staged.fd(), name, folder.fd(), name)) {
            error = tr("Could not save the copied world.");
            return false;
        }
        return true;
    }
    if (id != name && !moveNew(folder.fd(), id, folder.fd(), name)) {
        error = tr("Could not rename the world folder.");
        return false;
    }
    if (!changeWorldName(world, *root, name)) {
        if (id != name)
            moveNew(folder.fd(), name, folder.fd(), id);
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
    if (id == name)
        return;

    const auto target = fileInfo(folder.fd(), name);
    if (target) {
        if (target->st_dev != source->st_dev || target->st_ino != source->st_ino) {
            error = tr("A screenshot with this name already exists.");
            return;
        }
        // Permit case-only renames on case-insensitive filesystems.
        if (::renameat(folder.fd(), QFile::encodeName(id).constData(), folder.fd(), QFile::encodeName(name).constData()) != 0)
            error = tr("Could not rename the screenshot.");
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
    const auto world = childFolder(folder, {id}, false, error);
    const auto icon = fileInfo(world.fd(), "icon.png");
    if (!worldData(world) || !icon || !isRegular(*icon) || !trashEntry(world, "icon.png"))
        error = tr("Could not move the world icon to the Trash.");
}

void launchWorldTool(const Folder& folder, const QJsonObject& params, QString& error)
{
    const auto id = params.value("id").toString();
    if (!validName(id) || id.startsWith('.')) {
        error = tr("Choose a world to open with the tool.");
        return;
    }
    const auto world = childFolder(folder, {id}, false, error);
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
    if (!process.startDetached())
        error = tr("Could not start the selected world tool.");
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
    if (action != "trash" && (action != "enable" || !section.toggle || !params.value("enabled").isBool())) {
        error = tr("This action is not supported for this content.");
        return;
    }
    const auto ids = selectedIds(params);
    if (!ids || !folder.descriptor) {
        error = tr("Choose the content to edit.");
        return;
    }
    const bool enable = params.value("enabled").toBool();
    QList<QPair<QString, QString>> moves;
    for (const auto& id : *ids) {
        const auto info = fileInfo(folder.fd(), id);
        if (!info || !allowed(section, id, *info) || (action == "enable" && !isRegular(*info))) {
            error = tr("The selected entry is missing, linked, or cannot be edited this way.");
            return;
        }
        if (section.key == "worlds" && !worldData(childFolder(folder, {id}, false, error))) {
            error = tr("The selected folder is not a readable world.");
            return;
        }
        if (action == "enable" && disabled(id) == enable) {
            const auto target = enable ? enabledName(id) : id + disabledSuffix;
            if (!validName(target) || fileInfo(folder.fd(), target)) {
                error = tr("Content with the new name already exists or cannot be named this way.");
                return;
            }
            moves.append({id, target});
        }
    }
    if (action == "trash") {
        for (const auto& id : *ids) {
            if (!trashEntry(folder, id)) {
                error = tr("Could not move the selected content to the Trash.");
                return;
            }
        }
    } else {
        for (auto it = moves.begin(); it != moves.end(); ++it) {
            if (!moveNew(folder.fd(), it->first, folder.fd(), it->second)) {
                while (it != moves.begin()) {
                    --it;
                    moveNew(folder.fd(), it->second, folder.fd(), it->first);
                }
                error = tr("Could not change whether the selected content is enabled.");
                return;
            }
        }
    }
}

bool logName(const QString& name, bool root)
{
    return validName(name) && !name.startsWith('.') &&
           (name.endsWith(".log", Qt::CaseInsensitive) || name.endsWith(".log.gz", Qt::CaseInsensitive) ||
            (!root && (name.endsWith(".txt", Qt::CaseInsensitive) || name.endsWith(".txt.gz", Qt::CaseInsensitive))));
}

std::optional<QPair<QString, QString>> logLocation(const QString& id)
{
    const auto segments = id.split('/');
    if (segments.size() == 1 && logName(id, true))
        return qMakePair(QString{}, id);
    if (segments.size() == 2 && (segments.front() == "logs" || segments.front() == "crash-reports") && logName(segments.back(), false))
        return qMakePair(segments.front(), segments.back());
    return std::nullopt;
}

QJsonObject logs(const Folder& game, const QJsonObject& params, QString& error)
{
    const auto action = params.value("action").toString();
    const auto id = params.value("id").toString();
    if (action.isEmpty() && !params.contains("id")) {
        QJsonArray items;
        for (const auto& prefix : QStringList{"logs", "crash-reports", ""}) {
            auto folder = childFolder(game, prefix.isEmpty() ? QStringList{} : QStringList{prefix}, false, error);
            if (!error.isEmpty())
                return {};
            bool ok;
            auto names = directoryNames(folder, ok);
            if (!ok) {
                error = tr("Could not read the log folder.");
                return {};
            }
            names.sort(Qt::CaseInsensitive);
            for (const auto& name : names) {
                const auto info = fileInfo(folder.fd(), name);
                if (!info || !isRegular(*info) || !logName(name, prefix.isEmpty()))
                    continue;
                auto item = fileItem(folder, Section{}, name, *info);
                if (!prefix.isEmpty()) {
                    item.insert("id", prefix + '/' + name);
                    item.insert("detail", prefix);
                }
                items.append(item);
            }
        }
        return {{"directory", QDir(game.path).filePath("logs")}, {"items", items}};
    }
    if (action.isEmpty()) {
        const auto location = logLocation(id);
        if (!location) {
            error = tr("Choose a valid log file.");
            return {};
        }
        const auto& [prefix, name] = *location;
        const auto folder = childFolder(game, prefix.isEmpty() ? QStringList{} : QStringList{prefix}, false, error);
        bool ok, truncated;
        const auto bytes = readBounded(openRegular(folder.fd(), name), name.endsWith(".gz", Qt::CaseInsensitive), maxLogBytes, ok, truncated);
        if (!ok) {
            error = tr("Could not read the selected log file.");
            return {};
        }
        auto text = QString::fromUtf8(bytes);
        text.removeIf([](QChar c) { return c.category() == QChar::Other_Control && c != '\n' && c != '\r' && c != '\t'; });
        return {{"text", text}, {"truncated", truncated}};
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
        auto folder = childFolder(game, prefix.isEmpty() ? QStringList{} : QStringList{prefix}, false, error);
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
    const auto bytes = encodeNbt(entries.at(index).as<nbt::tag_compound>());
    return QString::number(index) + ':' + QString::fromLatin1(QCryptographicHash::hash(bytes, QCryptographicHash::Sha256).toHex());
}

std::optional<size_t> serverIndex(const nbt::tag_list& entries, const QString& id)
{
    bool ok;
    const auto index = id.section(':', 0, 0).toULongLong(&ok);
    if (ok && index < entries.size() && id == serverId(entries, index))
        return index;
    return std::nullopt;
}

QString serverResourcePolicy(const nbt::tag_compound& server)
{
    if (!server.has_key("acceptTextures", nbt::tag_type::Byte))
        return "ask";
    return server.at("acceptTextures").as<nbt::tag_byte>().get() ? "always" : "never";
}

QJsonObject servers(const Folder& game, const QJsonObject& params, QString& error)
{
    auto document = fileInfo(game.fd(), "servers.dat") ? readNbt(game, "servers.dat", false) : std::make_unique<nbt::tag_compound>();
    if (!document) {
        error = tr("Could not read servers.dat.");
        return {};
    }
    if (!document->has_key("servers"))
        document->put("servers", nbt::tag_list(nbt::tag_type::Compound));
    if (!document->has_key("servers", nbt::tag_type::List)) {
        error = tr("servers.dat does not contain a valid server list.");
        return {};
    }
    auto& entries = document->at("servers").as<nbt::tag_list>();
    if (entries.size() && entries.el_type() != nbt::tag_type::Compound) {
        error = tr("servers.dat does not contain a valid server list.");
        return {};
    }
    const auto action = params.value("action").toString();
    if (action.isEmpty()) {
        QJsonArray items;
        for (size_t i = 0; i < entries.size(); ++i) {
            const auto& server = entries.at(i).as<nbt::tag_compound>();
            const auto address = stringAt(server, "ip");
            items.append(QJsonObject{{"id", serverId(entries, i)}, {"name", stringAt(server, "name")},
                                     {"address", address}, {"detail", address}, {"resourcePolicy", serverResourcePolicy(server)},
                                     {"enabled", true}, {"kind", "server"}});
        }
        return {{"directory", game.path}, {"items", items}};
    }
    if (action == "add" || action == "edit") {
        const auto name = params.value("name").toString().trimmed();
        const auto address = params.value("address").toString().trimmed();
        const auto policy = params.value("resourcePolicy");
        const auto policyName = policy.toString();
        if (name.isEmpty() || name.size() > 255 || address.isEmpty() || address.size() > 255 ||
            std::any_of(name.begin(), name.end(), [](QChar c) { return c.category() == QChar::Other_Control; }) ||
            std::any_of(address.begin(), address.end(), [](QChar c) { return c.isSpace() || c.category() == QChar::Other_Control; })) {
            error = tr("Enter a server name and address.");
            return {};
        }
        if (!policy.isUndefined() && policyName != "ask" && policyName != "always" && policyName != "never") {
            error = tr("Choose Ask, Always, or Never for server resource packs.");
            return {};
        }
        if (action == "add")
            entries.emplace_back<nbt::tag_compound>();
        const auto index = action == "add" ? std::optional(entries.size() - 1) : serverIndex(entries, params.value("id").toString());
        if (!index) {
            error = tr("The server list changed. Select the server again.");
            return {};
        }
        auto& server = entries.at(*index).as<nbt::tag_compound>();
        server.put("name", name.toUtf8().toStdString());
        server.put("ip", address.toUtf8().toStdString());
        if (policyName == "ask")
            server.erase("acceptTextures");
        else if (!policy.isUndefined())
            server.put("acceptTextures", nbt::tag_byte(policyName == "always"));
    } else if (action == "move") {
        const auto index = serverIndex(entries, params.value("id").toString());
        const auto direction = params.value("direction").toString();
        if (!index || (direction != "up" && direction != "down")) {
            error = tr("Choose a server and a direction.");
            return {};
        }
        if ((direction == "up" && *index == 0) || (direction == "down" && *index + 1 == entries.size()))
            return {};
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
        std::sort(indices.rbegin(), indices.rend());
        for (auto index : indices) {
            auto cursor = entries.begin() + index;
            std::rotate(cursor, cursor + 1, entries.end());
            entries.pop_back();
        }
    } else {
        error = tr("This action is not supported for servers.");
        return {};
    }
    if (!game.descriptor || !writeAtomically(game, "servers.dat", encodeNbt(*document)))
        error = tr("Could not save servers.dat.");
    return {};
}

}  // namespace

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
    const bool add = action == "add" || (action == "importDownload" && section->key == "mods");
    const auto gameName = QFileInfo(instance->gameRoot()).fileName();
    auto game = childFolder(instanceFolder, {gameName}, add, error);
    if (!error.isEmpty())
        return {};

    try {
        if (section->key == "logs")
            return logs(game, params, error);
        if (section->key == "servers")
            return servers(game, params, error);
        QStringList folders{section->folder};
        if (section->key == "datapacks") {
            const auto world = params.value("world").toString();
            if (!world.isEmpty()) {
                if (world.startsWith('.')) {
                    error = tr("Choose a readable world for these data packs.");
                    return {};
                }
                const auto target = childFolder(game, {"saves", world}, false, error);
                if (!worldData(target)) {
                    error = tr("Choose a readable world for these data packs.");
                    return {};
                }
                folders = {"saves", world, "datapacks"};
            } else {
                const auto relative = QDir(game.path).relativeFilePath(absolutePickerPath(instance->dataPacksDir()));
                folders = relative.split('/');
            }
        }
        const auto folder = childFolder(game, folders, add, error);
        if (!error.isEmpty())
            return {};
        if (params.value("downloadCandidates").toBool() && !params.contains("action") && section->key == "mods")
            return listDownloads(folder, *section, error);
        if (params.contains("action")) {
            if (add)
                return addContent(folder, *section, params, error);
            if (section->key == "worlds" && params.value("action").toString() == "export")
                return exportWorld(instanceFolder, folder, params, error);
            editFiles(folder, *section, params, error);
            return {};
        }
        auto result = listing(folder, *section, error);
        if (error.isEmpty() && (section->key == "mods" || section->key == "coremods" || section->key == "nilmods")) {
            annotateModIssues(folder, instance, result);
            QString ignored;
            const auto config = childFolder(game, {"config"}, false, ignored);
            if (config.descriptor)
                result.insert("configDirectory", config.path);
        }
        return result;
    } catch (const std::exception&) {
        error = tr("Could not read or save the selected Minecraft content.");
        return {};
    }
}

}  // namespace Sheep
