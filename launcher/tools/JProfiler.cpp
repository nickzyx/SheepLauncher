#include "JProfiler.h"

#include <QDir>
#include <QFileInfo>

#include "BaseInstance.h"
#include "launch/LaunchTask.h"
#include "settings/SettingsObject.h"

namespace {

QString attachProgram(const QString& path)
{
#ifdef Q_OS_WIN
    return QDir(path).absoluteFilePath("bin/jpenable.exe");
#else
    return QDir(path).absoluteFilePath("bin/jpenable");
#endif
}

}  // namespace

class JProfiler : public BaseProfiler {
    Q_OBJECT
   public:
    JProfiler(SettingsObject* settings, BaseInstance* instance, QObject* parent = 0);

   protected:
    void beginProfilingImpl(LaunchTask* process) override;
};

JProfiler::JProfiler(SettingsObject* settings, BaseInstance* instance, QObject* parent) : BaseProfiler(settings, instance, parent) {}

void JProfiler::beginProfilingImpl(LaunchTask* process)
{
    const int listeningPort = globalSettings->get("JProfilerPort").toInt();
    QProcess* profiler = new QProcess(this);
    QStringList profilerArgs = { "-d", QString::number(process->pid()), "--gui", "-p", QString::number(listeningPort) };
    profiler->setArguments(profilerArgs);
    profiler->setProgram(attachProgram(globalSettings->get("JProfilerPath").toString()));
    startProfilerProcess(profiler, tr("JProfiler port: %1").arg(listeningPort));
}

void JProfilerFactory::registerSettings(SettingsObject* settings)
{
    settings->registerSetting("JProfilerPath");
    settings->registerSetting("JProfilerPort", 42042);
    globalSettings = settings;
}

BaseExternalTool* JProfilerFactory::createTool(BaseInstance* instance, QObject* parent)
{
    return new JProfiler(globalSettings, instance, parent);
}

bool JProfilerFactory::check(QString* error)
{
    return check(globalSettings->get("JProfilerPath").toString(), error);
}

bool JProfilerFactory::checkForLaunch(QString* error)
{
    if (!check(error)) {
        return false;
    }
    const int port = globalSettings->get("JProfilerPort").toInt();
    if (port < 1 || port > 65535) {
        *error = QObject::tr("Enter a JProfiler port between 1 and 65535 in Settings.");
        return false;
    }
    const QFileInfo helper(attachProgram(globalSettings->get("JProfilerPath").toString()));
    if (!helper.isFile() || !helper.isExecutable()) {
        *error = QObject::tr("JProfiler's attachment helper is missing or is not executable.");
        return false;
    }
    return true;
}

bool JProfilerFactory::check(const QString& path, QString* error)
{
    if (path.isEmpty()) {
        *error = QObject::tr("Empty path");
        return false;
    }
    QDir dir(path);
    if (!dir.exists()) {
        *error = QObject::tr("Path does not exist");
        return false;
    }
    if (!dir.exists("bin") || !(dir.exists("bin/jprofiler") || dir.exists("bin/jprofiler.exe")) || !dir.exists("bin/agent.jar")) {
        *error = QObject::tr("Invalid JProfiler install");
        return false;
    }
    return true;
}

#include "JProfiler.moc"
