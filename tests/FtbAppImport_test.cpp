// SPDX-License-Identifier: GPL-3.0-only

#include <unistd.h>

#include <QDir>
#include <QFile>
#include <QFileInfo>
#include <QImage>
#include <QJsonArray>
#include <QJsonDocument>
#include <QTemporaryDir>
#include <QTest>

#include "settings/INIFile.h"
#include "sheep/FtbAppImport.h"

namespace {

bool write(const QString& path, const QByteArray& bytes)
{
    QFile file(path);
    return file.open(QIODevice::WriteOnly) && file.write(bytes) == bytes.size() && file.flush();
}

QByteArray read(const QString& path)
{
    QFile file(path);
    return file.open(QIODevice::ReadOnly) ? file.readAll() : QByteArray{};
}

bool writeFixture(const QDir& pack, const QString& loader, const QString& args = "-Dftb.qa=true")
{
    const auto json = QJsonObject{
        { "name", "Local FTB Fixture" }, { "version", "9.1" }, { "mcVersion", "1.20.1" },
        { "modLoader", loader },         { "jvmArgs", args },  { "totalPlayTime", 123456 },
    };
    return pack.mkpath(".ftbapp") && write(pack.filePath("instance.json"), QJsonDocument(json).toJson()) &&
           write(pack.filePath(".ftbapp/data"), "fixture");
}

class FtbAppImportTest : public QObject {
    Q_OBJECT

   private slots:
    static void discovery();
    static void importFilesAndMetadata();
    static void unsafeSource();
};

void FtbAppImportTest::discovery()
{
    const QTemporaryDir fixture;
    QVERIFY(fixture.isValid());
    const QDir home(Sheep::ftbAppDirectory(fixture.path()));
#ifdef Q_OS_MACOS
    const QDir settings(home.filePath("Library/Application Support/.ftba"));
#else
    const QDir settings(home.filePath(".ftba"));
#endif
    const QDir installed(home.filePath("installed"));
    const QDir custom(home.filePath("custom"));
    QVERIFY(settings.mkpath("bin"));
    QVERIFY(write(settings.filePath("bin/settings.json"), QJsonDocument(QJsonObject{ { "instanceLocation", installed.path() } }).toJson()));
    QVERIFY(writeFixture(QDir(installed.filePath("pack")), "forge-47.2.0"));
    const QDir fallback(custom.filePath("pack"));
    QVERIFY(writeFixture(fallback, {}));
    QVERIFY(write(fallback.filePath(".ftbapp/version.json"),
                  R"({"targets":[{"name":"minecraft","version":"1.20.1"},{"name":"fabric","version":"0.16.10"}]})"));
    const QDir legacy(home.filePath("legacy/pack"));
    QVERIFY(writeFixture(legacy, "unknown-loader"));
    QVERIFY(write(legacy.filePath("version.json"),
                  R"({"targets":[{"name":"minecraft","version":"1.20.1"},{"name":"quilt","version":"0.26.4"}]})"));
    QVERIFY(custom.mkpath("broken"));
    QVERIFY(write(custom.filePath("broken/instance.json"), R"({"name":"Bad","mcVersion":"../invalid"})"));
    QVERIFY(QFile::link(installed.filePath("pack"), custom.filePath("linked")));

    const auto discovered = Sheep::listFtbAppInstances(home.path(), {});
    QCOMPARE(discovered.value("directory").toString(), installed.path());
    QCOMPARE(discovered.value("items").toArray().size(), 1);
    QCOMPARE(Sheep::listFtbAppInstances(home.path(), installed.path()).value("items").toArray().size(), 1);

    const auto merged = Sheep::listFtbAppInstances(home.path(), custom.path());
    QCOMPARE(merged.value("directory").toString(), custom.path());
    const auto rows = merged.value("items").toArray();
    QCOMPARE(rows.size(), 2);
    QCOMPARE(rows.at(0).toObject().value("loader").toString(), QString("Fabric 0.16.10"));
    QCOMPARE(rows.at(1).toObject().value("loader").toString(), QString("Forge 47.2.0"));

    const auto rootFallback = Sheep::listFtbAppInstances(home.path(), legacy.absolutePath() + "/..");
    const auto rootFallbackItems = rootFallback.value("items").toArray();
    QCOMPARE(rootFallbackItems.size(), 2);
    QCOMPARE(rootFallbackItems.at(0).toObject().value("loader").toString(), QString("Quilt 0.26.4"));
}

void FtbAppImportTest::importFilesAndMetadata()
{
    const QTemporaryDir fixture;
    QVERIFY(fixture.isValid());
    const QDir root(Sheep::ftbAppDirectory(fixture.path()));
    const QDir source(root.filePath("source"));
    const QDir staging(root.filePath("staging"));
    QVERIFY(writeFixture(source, "forge-47.2.0-build"));
    QVERIFY(staging.mkpath("."));
    const QString world("saves/Test/level.dat");
    QVERIFY(source.mkpath("saves/Test"));
    QVERIFY(write(source.filePath(world), "fixture world"));

    QImage image(8, 8, QImage::Format_RGB32);
    image.fill(Qt::red);
    QVERIFY(image.save(root.filePath("image.png"), "PNG"));
    QVERIFY(write(source.filePath(".ftbapp/logo"), QByteArray(1, '\0') + read(root.filePath("image.png"))));
    const auto result = Sheep::importFtbAppInstance(source.path(), staging.path(), "Imported FTB", "ftb_logo");
    QVERIFY(result.has_value());
    QVERIFY(!result->skippedJvmArgs);
    QVERIFY(!result->unsupportedLoader);
    QCOMPARE(QImage::fromData(result->iconPng).pixelColor(0, 0), QColor(Qt::red));
    QCOMPARE(read(staging.filePath("minecraft/.ftbapp/data")), QByteArray("fixture"));
    const auto copied = staging.filePath("minecraft/" + world);
    QCOMPARE(read(copied), QByteArray("fixture world"));
    QVERIFY(write(copied, "new world"));
    QCOMPARE(read(source.filePath(world)), QByteArray("fixture world"));

    INIFile config;
    QVERIFY(config.loadFile(staging.filePath("instance.cfg")));
    QCOMPARE(config.value("name").toString(), QString("Imported FTB"));
    QCOMPARE(config.value("iconKey").toString(), QString("ftb_logo"));
    QCOMPARE(config.value("totalTimePlayed").toLongLong(), 123);
    QVERIFY(config.value("OverrideJavaArgs").toBool());
    QCOMPARE(config.value("JvmArgs").toString(), QString("-Dftb.qa=true"));

    const auto pack = QJsonDocument::fromJson(read(staging.filePath("mmc-pack.json"))).object();
    const auto components = pack.value("components").toArray();
    QCOMPARE(components.size(), 2);
    QCOMPARE(components.at(0).toObject().value("version").toString(), QString("1.20.1"));
    QCOMPARE(components.at(1).toObject().value("uid").toString(), QString("net.minecraftforge"));
    QCOMPARE(components.at(1).toObject().value("version").toString(), QString("47.2.0-build"));

    image.fill(Qt::cyan);
    QVERIFY(image.save(source.filePath("folder.jpg"), "JPEG"));
    const auto icons = Sheep::listFtbAppInstances(root.filePath("absent-home"), root.path()).value("items").toArray();
    QCOMPARE(icons.size(), 1);
    const auto listedIcon = QByteArray::fromBase64(icons.at(0).toObject().value("iconPng").toString().toLatin1());
    const auto decoded = QImage::fromData(listedIcon);
    QVERIFY(!decoded.isNull());
    const auto pixel = decoded.pixelColor(0, 0);
    QVERIFY(pixel.red() < 10 && pixel.green() > 245 && pixel.blue() > 245);
}

void FtbAppImportTest::unsafeSource()
{
    const QTemporaryDir fixture;
    QVERIFY(fixture.isValid());
    const QDir root(Sheep::ftbAppDirectory(fixture.path()));
    const QDir source(root.filePath("source"));
    QDir staging(root.filePath("staging"));
    QVERIFY(writeFixture(source, "unknown-loader", "-Dfixture=true -javaagent:example.jar"));
    QVERIFY(source.mkpath("nested"));
    QVERIFY(!Sheep::canStageFtbAppImport(source.path(), source.filePath("nested")));
    QVERIFY(!Sheep::importFtbAppInstance(source.path(), source.filePath("nested"), "Unsafe", "ftb_logo"));

    QVERIFY(staging.mkpath("."));
    QVERIFY(write(root.filePath("outside"), "must remain outside"));
    QVERIFY(QFile::link(root.filePath("outside"), source.filePath("link")));
    QVERIFY(!Sheep::importFtbAppInstance(source.path(), staging.path(), "Unsafe", "ftb_logo"));
    QVERIFY(!QFileInfo::exists(staging.filePath("instance.cfg")));
    QVERIFY(!QFileInfo::exists(staging.filePath("minecraft/link")));
    QCOMPARE(read(root.filePath("outside")), QByteArray("must remain outside"));

    QVERIFY(QFile::remove(source.filePath("link")));
    QVERIFY(staging.removeRecursively());
    QVERIFY(staging.mkpath("."));
    QCOMPARE(::link(QFile::encodeName(root.filePath("outside")).constData(), QFile::encodeName(source.filePath("hardlink")).constData()),
             0);
    QVERIFY(!Sheep::importFtbAppInstance(source.path(), staging.path(), "Unsafe", "ftb_logo"));
    QVERIFY(QFile::remove(source.filePath("hardlink")));

    QVERIFY(staging.removeRecursively());
    QVERIFY(staging.mkpath("."));
    const auto result = Sheep::importFtbAppInstance(source.path(), staging.path(), "Unsafe JVM options", "ftb_logo");
    QVERIFY(result.has_value());
    QVERIFY(result->skippedJvmArgs);
    QVERIFY(result->unsupportedLoader);
    INIFile config;
    QVERIFY(config.loadFile(staging.filePath("instance.cfg")));
    QVERIFY(!config.contains("OverrideJavaArgs"));
    QVERIFY(!config.contains("JvmArgs"));
}

}  // namespace

// The shared test driver uses the external entry point generated by this macro.
// NOLINTNEXTLINE(misc-use-internal-linkage)
QTEST_GUILESS_MAIN(FtbAppImportTest)
#include "FtbAppImport_test.moc"
