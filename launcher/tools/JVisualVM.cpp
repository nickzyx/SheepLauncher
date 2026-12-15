#include "JVisualVM.h"

#include <QFileInfo>
#include <QStandardPaths>

#include "BaseInstance.h"
#include "launch/LaunchTask.h"
#include "settings/SettingsObject.h"

class JVisualVM : public BaseProfiler {
    Q_OBJECT
   public:
    JVisualVM(SettingsObject* settings, BaseInstance* instance, QObject* parent = 0);

   protected:
    void beginProfilingImpl(LaunchTask* process) override;
};

JVisualVM::JVisualVM(SettingsObject* settings, BaseInstance* instance, QObject* parent) : BaseProfiler(settings, instance, parent) {}

void JVisualVM::beginProfilingImpl(LaunchTask* process)
{
    auto* profiler = new QProcess(this);
    QStringList profilerArgs = { "--openpid", QString::number(process->pid()) };
    auto programPath = globalSettings->get("JVisualVMPath").toString();

    profiler->setArguments(profilerArgs);
    profiler->setProgram(QFileInfo(programPath).absoluteFilePath());

    startProfilerProcess(profiler, tr("VisualVM started"));
}

void JVisualVMFactory::registerSettings(SettingsObject* settings)
{
    QString defaultValue = QStandardPaths::findExecutable("jvisualvm");
    if (defaultValue.isNull()) {
        defaultValue = QStandardPaths::findExecutable("visualvm");
    }
    settings->registerSetting("JVisualVMPath", defaultValue);
    globalSettings = settings;
}

BaseExternalTool* JVisualVMFactory::createTool(BaseInstance* instance, QObject* parent)
{
    return new JVisualVM(globalSettings, instance, parent);
}

bool JVisualVMFactory::check(QString* error)
{
    return check(globalSettings->get("JVisualVMPath").toString(), error);
}

bool JVisualVMFactory::checkForLaunch(QString* error)
{
    if (!check(error)) {
        return false;
    }
    if (!QFileInfo(globalSettings->get("JVisualVMPath").toString()).isFile()) {
        *error = QObject::tr("Choose the VisualVM executable file in Settings.");
        return false;
    }
    return true;
}

bool JVisualVMFactory::check(const QString& path, QString* error)
{
    if (path.isEmpty()) {
        *error = QObject::tr("Empty path");
        return false;
    }
    QFileInfo finfo(path);
    if (!finfo.isExecutable() || !finfo.fileName().contains("visualvm")) {
        *error = QObject::tr("Invalid path to VisualVM");
        return false;
    }
    return true;
}

#include "JVisualVM.moc"
