// SPDX-License-Identifier: GPL-3.0-only

#include "InstanceArchive.h"

#include <dirent.h>
#include <sys/stat.h>
#include <unistd.h>

#include <QCoreApplication>
#include <QFile>
#include <QFileInfo>
#include <QJsonArray>
#include <QJsonDocument>
#include <QRegularExpression>
#include <QScopeGuard>
#include <QSet>
#include <QTemporaryDir>
#include <QUuid>
#include <QtConcurrentRun>
#include <algorithm>
#include <array>
#include <cerrno>
#include <cstdint>
#include <memory>
#include <utility>

#include "FileDescriptor.h"
#include "archive/ArchiveReader.h"
#include "archive/ArchiveWriter.h"
#include "modplatform/modrinth/ModrinthInstanceCreationTask.h"
#include "settings/INIFile.h"

namespace Sheep {
namespace {

constexpr auto g_folderOpenFlags = O_RDONLY | O_DIRECTORY | O_CLOEXEC | O_NOFOLLOW;
constexpr auto g_fileFlags = O_RDONLY | O_CLOEXEC | O_NOFOLLOW | O_NONBLOCK;
constexpr qsizetype g_maxEntries = 200000;
constexpr qsizetype g_maxDepth = 64;
constexpr qsizetype g_maxMetadata = 1024LL * 1024;
constexpr qsizetype g_maxModrinthIndex = 16LL * 1024 * 1024;
constexpr qint64 g_maxExpanded = 32LL * 1024 * 1024 * 1024;
constexpr std::array g_legacyPackFiles{ "modpack.jar", "version.json" };
constexpr auto g_gameOptionsFile = "options.txt";

enum class EntryType : std::uint8_t { Any, Directory, File };

QString tr(const char* message)
{
    return QCoreApplication::translate("InstanceArchive", message);
}

class Descriptor {
   public:
    explicit Descriptor(int descriptor) : m_fd(descriptor) {}
    Descriptor(const Descriptor&) = delete;
    Descriptor& operator=(const Descriptor&) = delete;
    ~Descriptor()
    {
        if (m_fd >= 0) {
            ::close(m_fd);
        }
    }
    int get() const { return m_fd; }

   private:
    int m_fd;
};

bool validComponent(const QString& name)
{
    return !name.isEmpty() && name != "." && name != ".." && QFile::encodeName(name).size() <= 255 && !name.contains(':') &&
           !name.contains('\\') && !name.contains(QChar::ReplacementCharacter) && !name.endsWith('.') && !name.endsWith(' ') &&
           std::ranges::none_of(name, [](QChar character) { return character.category() == QChar::Other_Control; });
}

bool privateDirectory(const QString& name)
{
    return name.compare(".git", Qt::CaseInsensitive) == 0 || name.compare(".ssh", Qt::CaseInsensitive) == 0;
}

bool excludedFile(const QString& name)
{
    static const QSet<QString> s_excluded{
        ".ds_store",
        ".env",
        ".git",
        ".ssh",
        "accounts.json",
        "credentials.json",
        "devicecodes.json",
        "launcher_accounts.json",
        "launcher_profiles.json",
        "session.lock",
        "thumbs.db",
        "usercache.json",
    };
    const auto folded = name.toCaseFolded();
    return s_excluded.contains(folded) || folded.startsWith(".env.") || folded.endsWith(".pem") || folded.endsWith(".key");
}

Result<QByteArray> portableProfile(const QByteArray& bytes)
{
    static const QRegularExpression s_identifier(QStringLiteral("^[A-Za-z0-9_+.-]{1,128}$"));
    static const QSet<QString> s_knownComponents{
        "net.minecraft",
        "org.lwjgl",
        "org.lwjgl3",
        "net.minecraftforge",
        "net.neoforged",
        "net.fabricmc.intermediary",
        "net.fabricmc.fabric-loader",
        "org.quiltmc.quilt-loader",
        "com.mumfrey.liteloader",
        "com.mojang.logging",
    };
    const auto profile = QJsonDocument::fromJson(bytes).object();
    const auto components = profile.value("components").toArray();
    if (profile.value("formatVersion") != QJsonValue(1) || components.isEmpty() || components.size() > 64) {
        return std::unexpected(tr("The instance has an invalid Minecraft component profile."));
    }

    QSet<QString> seen;
    QJsonArray sanitized;
    for (const auto& value : components) {
        const auto component = value.toObject();
        const auto uid = component.value("uid").toString();
        const auto version = component.value("version");
        const bool dependency = component.value("dependencyOnly").toBool();
        const bool enabled = !component.value("disabled").toBool();
        if (!s_knownComponents.contains(uid) || component.value("custom").toBool()) {
            return std::unexpected(tr("Instance archives support standard Minecraft and loader components."));
        }
        if (seen.contains(uid) ||
            (version.isUndefined()
                 ? (!dependency || uid == "net.minecraft")
                 : (!s_identifier.match(version.toString()).hasMatch() || version.toString() == "." || version.toString() == "..")) ||
            (uid == "net.minecraft" && !enabled)) {
            return std::unexpected(tr("The instance has an invalid Minecraft component profile."));
        }
        seen.insert(uid);
        QJsonObject safe{ { "uid", uid } };
        if (!version.isUndefined()) {
            safe.insert("version", version);
        }
        if (dependency) {
            safe.insert("dependencyOnly", true);
        }
        if (uid == "net.minecraft" || component.value("important").toBool()) {
            safe.insert("important", true);
        }
        if (!enabled) {
            safe.insert("disabled", true);
        }
        sanitized.append(safe);
    }
    if (!seen.contains("net.minecraft")) {
        return std::unexpected(tr("The instance archive has no Minecraft version."));
    }
    return QJsonDocument(QJsonObject{ { "formatVersion", 1 }, { "components", sanitized } }).toJson(QJsonDocument::Indented);
}

bool writeConfig(const QString& path, const QString& name, const QString& icon, bool imported)
{
    INIFile config;
    config.set("name", name);
    config.set("iconKey", icon);
    config.set("InstanceType", QString("OneSix"));
    if (imported) {
        config.set("uuid", QUuid::createUuid().toString(QUuid::Id128));
    }
    return config.saveFile(path);
}

Result<> scanZip(int descriptor,
                 const std::function<Result<>(MMCZip::ArchiveReader::File*, const QStringList&)>& visit,
                 qsizetype metadataLimit = g_maxMetadata)
{
    if (::lseek(descriptor, 0, SEEK_SET) != 0) {
        return std::unexpected(tr("Could not read the local archive."));
    }
    MMCZip::ArchiveReader archive(descriptor, metadataLimit);
    qsizetype count = 0;
    QSet<QString> seen;
    const auto parsed = archive.parse([&](MMCZip::ArchiveReader::File* file) -> Result<> {
        if (++count > g_maxEntries || file->isLink() || (!file->isFile() && !file->isDirectory())) {
            return std::unexpected(tr("The archive contains links, unsupported entries, or too many files."));
        }
        auto path = file->filename();
        if (file->isDirectory() && (path == "./" || path == ".")) {
            return file->skip();
        }
        while (path.startsWith("./")) {
            path.remove(0, 2);
        }
        if (file->isDirectory() && path.endsWith('/')) {
            path.chop(1);
        }
        const auto parts = path.split('/');
        if (parts.size() > g_maxDepth || path.size() > 4096 || !std::ranges::all_of(parts, validComponent)) {
            return std::unexpected(tr("The archive contains an invalid file path."));
        }
        const auto key = path.normalized(QString::NormalizationForm_C).toCaseFolded();
        if (seen.contains(key)) {
            return std::unexpected(tr("The archive contains conflicting file paths."));
        }
        seen.insert(key);
        return visit(file, parts);
    });
    if (!parsed && parsed.error().startsWith("Failed to open ZIP descriptor")) {
        return std::unexpected(tr("Could not open the selected ZIP archive."));
    }
    return parsed;
}

Result<> unpackEntry(MMCZip::ArchiveReader::File* entry, const QDir& destination, const QStringList& parts, qint64& expanded)
{
    const auto path = destination.filePath(parts.join('/'));
    if (entry->isDirectory()) {
        if (!QDir().mkpath(path)) {
            return std::unexpected(tr("Could not create a folder for the imported archive."));
        }
        return entry->skip();
    }
    QFile file(path);
    if (!QDir().mkpath(QFileInfo(path).absolutePath()) || !file.open(QIODevice::WriteOnly | QIODevice::NewOnly)) {
        return std::unexpected(tr("Could not create a file for the imported archive."));
    }

    std::array<char, 64UL * 1024> buffer{};
    for (;;) {
        const auto size = entry->read(buffer.data(), buffer.size());
        if (size == 0) {
            break;
        }
        if (size < 0 || size > g_maxExpanded - expanded || file.write(buffer.data(), size) != size) {
            return std::unexpected(tr("Could not read or unpack the archive within the size limit."));
        }
        expanded += size;
    }
    if (!file.flush()) {
        return std::unexpected(tr("Could not save an imported archive file."));
    }
    return {};
}

Result<> unpackModrinth(int descriptor, const QDir& staging)
{
    bool hasIndex = false;
    qint64 expanded = 0;
    TRY(scanZip(
        descriptor,
        [&](MMCZip::ArchiveReader::File* entry, const QStringList& parts) -> Result<> {
            if (parts == QStringList{ "modrinth.index.json" } && entry->isFile()) {
                auto bytes = entry->readAll();
                QFile index(staging.filePath(parts.first()));
                if (!bytes || !index.open(QIODevice::WriteOnly | QIODevice::NewOnly) || index.write(*bytes) != bytes->size() ||
                    !index.flush()) {
                    return std::unexpected(tr("Could not read the Modrinth pack index."));
                }
                hasIndex = true;
                return {};
            }
            if ((parts.first() == "overrides" || parts.first() == "client-overrides") && (parts.size() > 1 || entry->isDirectory()) &&
                std::ranges::none_of(parts, privateDirectory) && (!entry->isFile() || !excludedFile(parts.last()))) {
                return unpackEntry(entry, staging, parts, expanded);
            }
            return entry->skip();
        },
        g_maxModrinthIndex));
    if (!hasIndex) {
        return std::unexpected(tr("The archive does not contain a Modrinth pack index."));
    }
    return {};
}

Result<> unpackInstance(int descriptor, const QDir& staging, const QString& name, const QString& icon)
{
    QHash<QString, QByteArray> configs;
    QHash<QString, QByteArray> profiles;
    TRY(scanZip(descriptor, [&](MMCZip::ArchiveReader::File* entry, const QStringList& parts) -> Result<> {
        if (!entry->isFile() || (parts.last() != "instance.cfg" && parts.last() != "mmc-pack.json")) {
            return entry->skip();
        }
        auto& metadataFiles = parts.last() == "instance.cfg" ? configs : profiles;
        if (configs.size() + profiles.size() >= 16) {
            return std::unexpected(tr("The ZIP contains too many instance metadata files."));
        }
        auto data = entry->readAll();
        if (!data) {
            return std::unexpected(tr("Could not read the instance metadata."));
        }
        const auto parent = parts.sliced(0, parts.size() - 1).join('/');
        metadataFiles.insert(parent, std::move(*data));
        return {};
    }));

    QStringList roots;
    for (const auto& candidate : configs.keys()) {
        if (profiles.contains(candidate)) {
            roots.append(candidate);
        }
    }
    if (roots.size() != 1) {
        return std::unexpected(tr("Choose a ZIP containing one Prism or MultiMC instance."));
    }
    const auto root = roots.first();
    INIFile original;
    if (!original.loadFile(configs.value(root))) {
        return std::unexpected(tr("The instance settings are invalid."));
    }
    const auto type = original.value("InstanceType").toString();
    if (!type.isEmpty() && type != "OneSix") {
        return std::unexpected(tr("This legacy instance type cannot be imported."));
    }

    TRY_INTO(const auto profile, portableProfile(profiles.value(root)));
    const auto prefix = root.isEmpty() ? QString() : root + '/';
    QString sourceGame;
    qint64 expanded = 0;
    const InstanceExportOptions supported{ .saves = true, .gameOptions = true };
    TRY(scanZip(descriptor, [&](MMCZip::ArchiveReader::File* entry, const QStringList& parts) -> Result<> {
        const auto path = parts.join('/');
        if (!path.startsWith(prefix) || path.size() == prefix.size()) {
            return entry->skip();
        }
        auto relative = path.mid(prefix.size()).split('/');
        if (relative.first() == "patches") {
            if (entry->isFile()) {
                return std::unexpected(tr("Instances with custom launcher components cannot be imported."));
            }
            return entry->skip();
        }
        if (relative.first() != ".minecraft" && relative.first() != "minecraft") {
            return entry->skip();
        }
        if (sourceGame.isEmpty()) {
            sourceGame = relative.first();
        } else if (sourceGame != relative.first()) {
            return std::unexpected(tr("The ZIP contains multiple Minecraft directories."));
        }
        if (relative.size() == 1 || std::ranges::any_of(relative, privateDirectory) || (entry->isFile() && excludedFile(relative.last()))) {
            return entry->skip();
        }
        const auto& folder = relative.at(1);
        if (supported.includesFolder(folder)) {
            if (relative.size() == 2 && !entry->isDirectory()) {
                return std::unexpected(tr("A selected Minecraft content folder is not a directory."));
            }
        } else if ((supported.gameOptions && relative.size() == 2 && folder == g_gameOptionsFile) ||
                   (supported.mods && relative.size() == 3 && folder == "bin" &&
                    std::ranges::any_of(g_legacyPackFiles, [&](const char* file) { return relative.last() == file; }))) {
            if (!entry->isFile()) {
                return std::unexpected(tr("A selected Minecraft content file is not a regular file."));
            }
        } else {
            return entry->skip();
        }
        relative.first() = "minecraft";
        return unpackEntry(entry, staging, relative, expanded);
    }));

    QFile target(staging.filePath("mmc-pack.json"));
    if (!staging.mkpath("minecraft") || !target.open(QIODevice::WriteOnly | QIODevice::NewOnly) ||
        target.write(profile) != profile.size() || !target.flush() || !writeConfig(staging.filePath("instance.cfg"), name, icon, true)) {
        return std::unexpected(tr("Could not save the imported instance metadata."));
    }
    return {};
}

struct LoaderMapping {
    const char* uid;
    const char* curse;
    const char* modrinth;
};
constexpr std::array g_loaders{
    LoaderMapping{ .uid = "net.minecraftforge", .curse = "forge", .modrinth = "forge" },
    LoaderMapping{ .uid = "net.neoforged", .curse = "neoforge", .modrinth = "neoforge" },
    LoaderMapping{ .uid = "net.fabricmc.fabric-loader", .curse = "fabric", .modrinth = "fabric-loader" },
    LoaderMapping{ .uid = "org.quiltmc.quilt-loader", .curse = "quilt", .modrinth = "quilt-loader" },
};

Result<QJsonArray> curseReferences(const QJsonValue& value)
{
    if (!value.isArray() || value.toArray().size() > 10000) {
        return std::unexpected(tr("Invalid CurseForge file list."));
    }
    QJsonArray files;
    for (const auto& item : value.toArray()) {
        const auto obj = item.toObject();
        const auto project = obj.value("projectID").toInteger();
        const auto file = obj.value("fileID").toInteger();
        const auto required = obj.value("required");
        if (project <= 0 || file <= 0 || !required.isBool()) {
            return std::unexpected(tr("Invalid CurseForge file reference."));
        }
        files.append(QJsonObject{ { "projectID", project }, { "fileID", file }, { "required", required } });
    }
    return files;
}

Result<qsizetype> unpackCurse(int descriptor, const QDir& staging, const QString& name, const QString& icon, const QJsonObject& manifest)
{
    const auto minecraft = manifest.value("minecraft").toObject();
    const auto loaders = minecraft.value("modLoaders");
    const auto overrides = manifest.value("overrides").toString();
    if (manifest.value("manifestType") != QJsonValue("minecraftModpack") || manifest.value("manifestVersion") != QJsonValue(1) ||
        !loaders.isArray() || loaders.toArray().size() > 1 || !validComponent(overrides) || privateDirectory(overrides)) {
        return std::unexpected(tr("Choose a CurseForge v1 modpack with one overrides folder and at most one loader."));
    }
    TRY_INTO(const auto files, curseReferences(manifest.value("files")));
    QJsonArray components{ QJsonObject{ { "uid", "net.minecraft" }, { "version", minecraft.value("version") } } };
    for (const auto& loader : loaders.toArray()) {
        const auto id = loader.toObject().value("id").toString();
        const auto* const match =
            std::ranges::find_if(g_loaders, [&](const auto& mapping) { return id.startsWith(QString::fromLatin1(mapping.curse) + "-"); });
        if (match == std::end(g_loaders)) {
            return std::unexpected(tr("Unsupported CurseForge mod loader."));
        }
        auto version = id.mid(id.indexOf('-') + 1);
        if (id.startsWith("neoforge-1.20.1-") && minecraft.value("version") == QJsonValue("1.20.1")) {
            version.remove(0, 7);
        }
        if (version == "latest" || version == "recommended") {
            return std::unexpected(tr("Offline imports need an exact loader version."));
        }
        components.append(QJsonObject{ { "uid", match->uid }, { "version", version } });
    }
    TRY_INTO(const auto profile,
             portableProfile(QJsonDocument(QJsonObject{ { "formatVersion", 1 }, { "components", components } }).toJson()));
    qint64 expanded = 0;
    TRY(scanZip(descriptor, [&](MMCZip::ArchiveReader::File* entry, const QStringList& parts) -> Result<> {
        if (parts.first() != overrides || parts.size() < 2 || std::ranges::any_of(parts, privateDirectory) || excludedFile(parts.last())) {
            return entry->skip();
        }
        auto relative = parts;
        relative.first() = "minecraft";
        return unpackEntry(entry, staging, relative, expanded);
    }));
    QFile target(staging.filePath("mmc-pack.json"));
    if (!staging.mkpath("minecraft") || !target.open(QIODevice::WriteOnly | QIODevice::NewOnly) ||
        target.write(profile) != profile.size() || !target.flush() || !writeConfig(staging.filePath("instance.cfg"), name, icon, true)) {
        return std::unexpected(tr("Could not save the imported instance metadata."));
    }
    if (!files.isEmpty()) {
        QFile list(staging.filePath("curseforge-files.json"));
        const auto data = QJsonDocument(files).toJson(QJsonDocument::Compact);
        if (!list.open(QIODevice::WriteOnly | QIODevice::NewOnly) || list.write(data) != data.size() || !list.flush()) {
            return std::unexpected(tr("Could not save the CurseForge dependency list."));
        }
    }
    return files.size();
}

Result<QByteArray> readMetadata(int folder, const char* name)
{
    const Descriptor descriptor(openFileAt(folder, name, g_fileFlags));
    struct stat info = {};
    QFile data;
    if (descriptor.get() < 0 || ::fstat(descriptor.get(), &info) != 0 || !S_ISREG(info.st_mode) || info.st_nlink != 1 ||
        info.st_size > g_maxMetadata || !data.open(descriptor.get(), QIODevice::ReadOnly)) {
        return std::unexpected(tr("Could not read the instance metadata."));
    }
    auto bytes = data.read(g_maxMetadata + 1);
    if (bytes.size() != info.st_size) {
        return std::unexpected(tr("Could not read the instance metadata."));
    }
    return bytes;
}

Result<QStringList> namesInDirectory(int folder)
{
    const int descriptor = openFileAt(folder, ".", g_folderOpenFlags);
    const std::unique_ptr<DIR, decltype(&::closedir)> entries(descriptor < 0 ? nullptr : ::fdopendir(descriptor), ::closedir);
    if (!entries) {
        if (descriptor >= 0) {
            ::close(descriptor);
        }
        return std::unexpected(tr("Could not read an instance folder."));
    }
    QStringList names;
    for (;;) {
        errno = 0;
        const auto* entry = ::readdir(entries.get());
        if (!entry) {
            if (errno != 0) {
                return std::unexpected(tr("Could not read an instance folder."));
            }
            break;
        }
        const auto name = QFile::decodeName(std::data(entry->d_name));
        if (name != "." && name != "..") {
            names.append(name);
        }
        if (names.size() > g_maxEntries) {
            return std::unexpected(tr("The selected instance has too many files to export."));
        }
    }
    names.sort();
    return names;
}

class ArchiveContents {
   public:
    ArchiveContents(MMCZip::ArchiveWriter* writer, const InstanceExportOptions& options, QJsonArray* preview)
        : m_writer(writer), m_options(&options), m_preview(preview)
    {}

    Result<> addOptionalFile(int folder, const char* name, const QString& path)
    {
        struct stat info = {};
        if (::fstatat(folder, name, &info, AT_SYMLINK_NOFOLLOW) != 0 && errno == ENOENT) {
            return {};
        }
        return add(folder, QString::fromLatin1(name), path, EntryType::File, 3);
    }

    Result<> add(int folder, const QString& name, const QString& path, EntryType type, qsizetype depth = 2)
    {
        if (!validComponent(name) || ++m_count > g_maxEntries || depth > g_maxDepth || path.size() > 4096) {
            return std::unexpected(tr("A selected instance file has an invalid path or exceeds the archive limits."));
        }
        const auto key = path.normalized(QString::NormalizationForm_C).toCaseFolded();
        if (m_paths.contains(key)) {
            return std::unexpected(tr("Selected instance files have conflicting paths."));
        }
        m_paths.insert(key);
        const auto encoded = QFile::encodeName(name);
        struct stat info = {};
        if (::fstatat(folder, encoded.constData(), &info, AT_SYMLINK_NOFOLLOW) != 0) {
            return std::unexpected(tr("Could not read a selected instance file."));
        }
        if (privateDirectory(name) || (!S_ISDIR(info.st_mode) && excludedFile(name))) {
            return {};
        }
        if (type == EntryType::Directory && !S_ISDIR(info.st_mode)) {
            return std::unexpected(tr("A selected Minecraft content folder is linked or is not a directory."));
        }
        if (type == EntryType::File && !S_ISREG(info.st_mode)) {
            return std::unexpected(tr("A selected Minecraft content file is linked or is not a regular file."));
        }
        if (S_ISDIR(info.st_mode)) {
            const Descriptor child(openFileAt(folder, encoded.constData(), g_folderOpenFlags));
            TRY_INTO(const auto names, namesInDirectory(child.get()));
            if (m_writer && !m_options->selected) {
                TRY(m_writer->addDirectory(path));
            }
            for (const auto& file : names) {
                TRY(add(child.get(), file, path + '/' + file, EntryType::Any, depth + 1));
            }
            return {};
        }

        const auto relative = path.mid(path.indexOf('/') + 1);
        if (m_options->selected && !m_options->selected->contains(relative)) {
            return {};
        }
        if (m_preview) {
            if (!S_ISREG(info.st_mode) || info.st_nlink != 1) {
                return std::unexpected(tr("A selected instance file is linked or is not a regular file."));
            }
            m_previewBytes += relative.toUtf8().size();
            if (m_preview->size() >= 5000 || m_previewBytes > 500000) {
                return std::unexpected(tr("Too many files to preview. Select fewer categories."));
            }
            m_preview->append(relative);
            return {};
        }
        const Descriptor descriptor(S_ISREG(info.st_mode) ? openFileAt(folder, encoded.constData(), g_fileFlags) : -1);
        QFile file;
        if (descriptor.get() < 0 || ::fstat(descriptor.get(), &info) != 0 || !S_ISREG(info.st_mode) || info.st_nlink != 1 ||
            info.st_size > g_maxExpanded - m_expanded || !file.open(descriptor.get(), QIODevice::ReadOnly)) {
            return std::unexpected(tr("A selected instance file is linked, unreadable, or exceeds the archive size limit."));
        }
        m_expanded += info.st_size;
        TRY(m_writer->addFile(path, file, info.st_size, QDateTime::fromSecsSinceEpoch(info.st_mtime)));
        ++m_written;
        return {};
    }

    Result<> verifySelection() const
    {
        if (m_writer && m_options->selected && m_written != m_options->selected->size()) {
            return std::unexpected(tr("Some selected files are no longer available. Refresh the file list and try again."));
        }
        return {};
    }

   private:
    MMCZip::ArchiveWriter* m_writer;
    const InstanceExportOptions* m_options;
    QJsonArray* m_preview;
    qsizetype m_previewBytes = 0;
    qsizetype m_count = 3;
    qsizetype m_written = 0;
    qint64 m_expanded = 0;
    QSet<QString> m_paths;
};

Result<> writePackIndex(MMCZip::ArchiveWriter& writer,
                        int instance,
                        const QByteArray& profile,
                        const QString& name,
                        const InstanceExportOptions& options)
{
    QJsonObject dependencies;
    QJsonArray loaders;
    const auto components = QJsonDocument::fromJson(profile).object().value("components").toArray();
    for (const auto& item : components) {
        const auto component = item.toObject();
        if (component.value("uid") == QJsonValue("net.minecraft")) {
            dependencies.insert("minecraft", component.value("version"));
        }
    }
    for (const auto& item : components) {
        const auto component = item.toObject();
        if (component.value("disabled").toBool()) {
            continue;
        }
        const auto uid = component.value("uid").toString();
        const auto version = component.value("version").toString();
        if (uid == "com.mumfrey.liteloader") {
            return std::unexpected(tr("Use an instance ZIP to export LiteLoader."));
        }
        for (const auto& loader : g_loaders) {
            if (uid != loader.uid) {
                continue;
            }
            if (version.isEmpty() || !loaders.isEmpty()) {
                return std::unexpected(tr("Choose one loader with an exact version."));
            }
            dependencies.insert(loader.modrinth, version);
            auto id = QString::fromLatin1(loader.curse) + "-" + version;
            if (uid == "net.neoforged" && dependencies.value("minecraft") == QJsonValue("1.20.1")) {
                id = "neoforge-1.20.1-" + version;
            }
            loaders.append(QJsonObject{ { "id", id }, { "primary", true } });
        }
    }
    QJsonObject index{ { "name", name }, { "files", QJsonArray{} } };
    if (options.format == "modrinth") {
        index.insert("formatVersion", 1);
        index.insert("game", "minecraft");
        index.insert("versionId", options.version);
        index.insert("dependencies", dependencies);
        return writer.addFile("modrinth.index.json", QJsonDocument(index).toJson());
    }
    if (options.references) {
        TRY_INTO(const auto data, readMetadata(instance, "curseforge-files.json"));
        TRY_INTO(const auto files, curseReferences(QJsonDocument::fromJson(data).array()));
        if (files.isEmpty()) {
            return std::unexpected(tr("No saved CurseForge file references were found."));
        }
        index.insert("files", files);
    }
    index.insert("manifestType", "minecraftModpack");
    index.insert("manifestVersion", 1);
    index.insert("version", options.version);
    index.insert("author", options.author);
    index.insert("overrides", "overrides");
    index.insert("minecraft", QJsonObject{ { "version", dependencies.value("minecraft") }, { "modLoaders", loaders } });
    return writer.addFile("manifest.json", QJsonDocument(index).toJson());
}

Result<> walkContent(int instance,
                     const QString& game,
                     const InstanceExportOptions& options,
                     MMCZip::ArchiveWriter* writer,
                     QJsonArray* preview)
{
    const QString prefix = options.format == "instance" ? "minecraft/" : "overrides/";
    const Descriptor gameFolder(openFileAt(instance, QFile::encodeName(game).constData(), g_folderOpenFlags));
    ArchiveContents contents(writer, options, preview);
    if (gameFolder.get() >= 0) {
        TRY_INTO(const auto names, namesInDirectory(gameFolder.get()));
        for (const auto& entry : names) {
            if (options.includesFolder(entry)) {
                TRY(contents.add(gameFolder.get(), entry, prefix + entry, EntryType::Directory));
            } else if (options.gameOptions && entry == g_gameOptionsFile) {
                TRY(contents.add(gameFolder.get(), entry, prefix + entry, EntryType::File));
            } else if (options.mods && entry == "bin") {
                const Descriptor bin(openFileAt(gameFolder.get(), "bin", g_folderOpenFlags));
                if (bin.get() < 0) {
                    return std::unexpected(tr("Could not open the Minecraft bin folder."));
                }
                for (const auto* file : g_legacyPackFiles) {
                    TRY(contents.addOptionalFile(bin.get(), file, prefix + "bin/" + QString::fromLatin1(file)));
                }
            }
        }
    } else if (errno != ENOENT) {
        return std::unexpected(tr("Could not open the Minecraft folder."));
    }
    return contents.verifySelection();
}

Result<> writeArchive(int descriptor,
                      int instance,
                      const QString& game,
                      const QString& name,
                      const QString& icon,
                      const InstanceExportOptions& options)
{
    const Descriptor patches(openFileAt(instance, "patches", g_folderOpenFlags));
    if (patches.get() >= 0) {
        TRY_INTO(const auto names, namesInDirectory(patches.get()));
        if (std::ranges::any_of(names, [](const QString& entry) { return entry.endsWith(".json", Qt::CaseInsensitive); })) {
            return std::unexpected(tr("Instances with custom launcher components cannot be exported."));
        }
    } else if (errno != ENOENT) {
        return std::unexpected(tr("Could not read the launcher components."));
    }

    TRY_INTO(const auto profile, readMetadata(instance, "mmc-pack.json").and_then(portableProfile));
    const QTemporaryDir temporary;
    const auto config = temporary.filePath("instance.cfg");
    QFile settings(config);
    if (!temporary.isValid() || !writeConfig(config, name, icon, false) || !settings.open(QIODevice::ReadOnly)) {
        return std::unexpected(tr("Could not prepare the instance settings for export."));
    }

    MMCZip::ArchiveWriter writer("instance ZIP");
    TRY(writer.open(descriptor));
    if (options.format == "instance") {
        TRY(writer.addFile("instance.cfg", settings, settings.size(), QFileInfo(settings).lastModified()));
        TRY(writer.addFile("mmc-pack.json", profile));
        TRY(writer.addDirectory("minecraft"));
    } else {
        TRY(writePackIndex(writer, instance, profile, name, options));
        TRY(writer.addDirectory("overrides"));
    }

    TRY(walkContent(instance, game, options, &writer, nullptr));
    return writer.close();
}

}  // namespace

Result<LocalInstanceImport::ImportResult> LocalInstanceImport::unpackArchive(const QString& path,
                                                                             const QString& staging,
                                                                             const QString& name,
                                                                             const QString& icon,
                                                                             Options options)
{
    const Descriptor source(openFile(QFile::encodeName(path).constData(), g_fileFlags));
    struct stat info = {};
    const QFileInfo target(staging);
    if (source.get() < 0 || ::fstat(source.get(), &info) != 0 || !S_ISREG(info.st_mode) || !target.isDir() || target.isSymLink() ||
        target.canonicalFilePath() != target.absoluteFilePath()) {
        return std::unexpected(tr("Could not open the local archive or its staging folder."));
    }
    bool index = false;
    bool prism = false;
    QByteArray manifest;
    TRY(scanZip(
        source.get(),
        [&](MMCZip::ArchiveReader::File* entry, const QStringList& parts) -> Result<> {
            if (entry->isFile()) {
                index |= parts == QStringList{ "modrinth.index.json" };
                prism |= parts.last() == "instance.cfg" && parts.size() <= 2;
                if (parts == QStringList{ "manifest.json" }) {
                    auto data = entry->readAll();
                    if (!data) {
                        return std::unexpected(data.error());
                    }
                    manifest = std::move(*data);
                    return {};
                }
            }
            return entry->skip();
        },
        g_maxModrinthIndex));
    const auto curse = QJsonDocument::fromJson(manifest).object();
    const bool hasCurse = curse.contains("manifestType");
    if (hasCurse && options.remote) {
        return std::unexpected(tr("CurseForge modpacks can only be imported from local archive files."));
    }
    if (static_cast<int>(index) + static_cast<int>(prism) + static_cast<int>(hasCurse) > 1 || (options.modrinth && !index)) {
        return std::unexpected(tr("The archive has conflicting or missing pack metadata."));
    }
    if (index) {
        TRY(unpackModrinth(source.get(), QDir(staging)));
        return ImportResult{ .modrinth = true, .references = 0 };
    }
    if (hasCurse) {
        TRY_INTO(const auto references, unpackCurse(source.get(), QDir(staging), name, icon, curse));
        return ImportResult{ .modrinth = false, .references = references };
    }
    TRY(unpackInstance(source.get(), QDir(staging), name, icon));
    return ImportResult{};
}

LocalInstanceImport::LocalInstanceImport(QString archivePath, Options options) : m_archivePath(std::move(archivePath)), m_options(options)
{}

void LocalInstanceImport::executeTask()
{
    setStatus(tr("Extracting instance archive"));
    connect(&m_unpack, &QFutureWatcher<Result<ImportResult>>::finished, this, &LocalInstanceImport::unpacked);
    m_unpack.setFuture(QtConcurrent::run(unpackArchive, m_archivePath, m_stagingPath, name(), m_instIcon, m_options));
}

bool LocalInstanceImport::abort()
{
    return m_install && m_install->abort();
}

void LocalInstanceImport::unpacked()
{
    const auto result = m_unpack.result();
    if (!result) {
        emitFailed(result.error());
        return;
    }
    if (result->references != 0) {
        logWarning(tr("Imported overrides only. %1 CurseForge files were not downloaded. Check curseforge-files.json in the instance "
                      "folder and install required files before playing.")
                       .arg(result->references));
    }
    if (!result->modrinth) {
        emitSucceeded();
        return;
    }

    const auto install = makeShared<ModrinthCreationTask>(m_stagingPath, false, m_globalSettings, nullptr, QString());
    install->modrinthPrompt = modrinthPrompt;
    if (!modrinthPrompt && !m_options.remote && m_options.allowBundledMods.has_value()) {
        install->setLocalBundledModsConsent(*m_options.allowBundledMods);
    }
    install->setName(modifiedName());
    install->setIcon(m_instIcon);
    install->setGroup(m_instGroup);
    propagateFromOther(install.get());
    connect(install.get(), &Task::succeeded, this, &LocalInstanceImport::emitSucceeded);
    connect(install.get(), &Task::failed, this, &LocalInstanceImport::emitFailed);
    connect(install.get(), &Task::aborted, this, &LocalInstanceImport::emitAborted);
    connect(install.get(), &Task::abortStatusChanged, this, &LocalInstanceImport::setAbortable);
    connect(install.get(), &Task::warningLogged, this, [this](const QString& warning) { logWarning(warning); });
    m_install = install;
    install->start();
}

Result<InstanceExportOptions> InstanceExportOptions::parse(const QJsonValue& value)
{
    InstanceExportOptions options;
    if (value.isUndefined()) {
        return options;
    }
    if (!value.isObject()) {
        return std::unexpected(tr("Instance export options must be an object."));
    }
    static const QHash<QString, bool InstanceExportOptions::*> s_fields{
        { "mods", &InstanceExportOptions::mods },
        { "config", &InstanceExportOptions::config },
        { "resourcePacks", &InstanceExportOptions::resourcePacks },
        { "shaderPacks", &InstanceExportOptions::shaderPacks },
        { "saves", &InstanceExportOptions::saves },
        { "packData", &InstanceExportOptions::packData },
        { "gameOptions", &InstanceExportOptions::gameOptions },
    };
    auto fields = value.toObject();
    if (fields.contains("format")) {
        options.format = fields.take("format").toString();
    }
    if (fields.contains("version")) {
        options.version = fields.take("version").toString().trimmed();
    }
    options.author = fields.take("author").toString().trimmed();
    options.references = fields.take("references").toBool();
    if ((options.format != "instance" && options.format != "modrinth" && options.format != "curseforge") || options.version.isEmpty() ||
        options.version.size() > 128 || options.author.size() > 128 || (options.references && options.format != "curseforge")) {
        return std::unexpected(tr("Invalid pack format, author or version."));
    }
    if (fields.contains("selected")) {
        const auto selected = fields.take("selected");
        if (!selected.isArray() || selected.toArray().size() > 5000) {
            return std::unexpected(tr("Invalid file selection."));
        }
        options.selected.emplace();
        for (const auto& item : selected.toArray()) {
            if (!item.isString()) {
                return std::unexpected(tr("Invalid file selection."));
            }
            options.selected->insert(item.toString());
        }
    }
    for (auto it = fields.constBegin(); it != fields.constEnd(); ++it) {
        const auto field = s_fields.value(it.key());
        if (!field || !it.value().isBool()) {
            return std::unexpected(tr("Invalid instance export option."));
        }
        options.*field = it.value().toBool();
    }
    return options;
}

bool InstanceExportOptions::includesFolder(const QString& folder) const
{
    return (mods && (folder == "mods" || folder == "coremods" || folder == "nilmods")) ||
           (config && (folder == "config" || folder == "defaultconfigs" || folder == "kubejs" || folder == "scripts")) ||
           (resourcePacks && (folder == "resourcepacks" || folder == "texturepacks")) || (shaderPacks && folder == "shaderpacks") ||
           (saves && folder == "saves") ||
           (packData && (folder == "datapacks" || folder == "fancymenu_data" || folder == "resources" || folder == "asm"));
}

Result<QJsonObject> previewInstanceArchive(int instance, const QString& game, const InstanceExportOptions& options)
{
    QJsonArray files;
    TRY(walkContent(instance, game, options, nullptr, &files));
    return QJsonObject{ { "files", files } };
}

Result<> exportInstanceArchive(int instanceDescriptor,
                               const QString& instance,
                               const QString& gameDirectory,
                               const QString& destination,
                               const QString& name,
                               const QString& icon,
                               const InstanceExportOptions& options)
{
    const QFileInfo output(destination);
    const auto parent = output.dir().canonicalPath();
    if (!output.isAbsolute() || destination.contains(QChar::Null) || destination.split('/').contains("..") ||
        output.suffix().compare(options.format == "modrinth" ? "mrpack" : "zip", Qt::CaseInsensitive) != 0 ||
        !validComponent(output.fileName()) || parent.isEmpty() || parent == instance || parent.startsWith(instance + '/')) {
        return std::unexpected(tr("Choose a new archive with the correct extension outside the instance folder."));
    }
    const Descriptor target(openFile(QFile::encodeName(parent).constData(), g_folderOpenFlags));
    if (target.get() < 0) {
        return std::unexpected(tr("Could not open the export destination."));
    }

    const auto finalName = QFile::encodeName(output.fileName());
    struct stat existing = {};
    if (::fstatat(target.get(), finalName.constData(), &existing, AT_SYMLINK_NOFOLLOW) == 0 || errno != ENOENT) {
        return std::unexpected(tr("Choose an export filename that does not already exist."));
    }
    const auto temporary = QFile::encodeName(".sheep-export-" + QUuid::createUuid().toString(QUuid::Id128));
    const Descriptor archive(openFileAt(target.get(), temporary.constData(), O_WRONLY | O_CREAT | O_EXCL | O_CLOEXEC | O_NOFOLLOW, 0600));
    if (archive.get() < 0) {
        return std::unexpected(tr("Could not create a temporary file for the instance export."));
    }
    const auto cleanup = qScopeGuard([&] { ::unlinkat(target.get(), temporary.constData(), 0); });
    TRY(writeArchive(archive.get(), instanceDescriptor, gameDirectory, name, icon, options));
    if (::fsync(archive.get()) != 0) {
        return std::unexpected(tr("Could not save the instance ZIP."));
    }
    if (::linkat(target.get(), temporary.constData(), target.get(), finalName.constData(), 0) != 0) {
        return std::unexpected(errno == EEXIST ? tr("Choose an export filename that does not already exist.")
                                               : tr("Could not save the instance ZIP."));
    }
    return {};
}

}  // namespace Sheep
