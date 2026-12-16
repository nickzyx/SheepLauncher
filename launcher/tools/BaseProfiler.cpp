#include "BaseProfiler.h"
#include "QObjectPtr.h"

#include <QProcess>

BaseProfiler::BaseProfiler(SettingsObject* settings, BaseInstance* instance, QObject* parent) : BaseExternalTool(settings, instance, parent)
{}

void BaseProfiler::beginProfiling(LaunchTask* process)
{
    beginProfilingImpl(process);
}

void BaseProfiler::startProfilerProcess(QProcess* process, const QString& readyMessage)
{
    m_profilerProcess = process;
    connect(process, &QProcess::started, this, [this, readyMessage] { emit readyToLaunch(readyMessage); });
    connect(process, &QProcess::errorOccurred, this, [this](QProcess::ProcessError error) {
        if (error == QProcess::FailedToStart) {
            emit abortLaunch(tr("The profiler process could not be started. Check its installation in Settings."));
        }
    });
    connect(process, &QProcess::finished, this, [this, process](int exitCode, QProcess::ExitStatus status) {
        m_profilerProcess = nullptr;
        process->deleteLater();
        if (status == QProcess::CrashExit || exitCode != 0) {
            emit abortLaunch(tr("The profiler process exited unsuccessfully."));
        }
    });
    process->start();
}

void BaseProfiler::abortProfiling()
{
    abortProfilingImpl();
}

void BaseProfiler::abortProfilingImpl()
{
    if (!m_profilerProcess) {
        return;
    }
    m_profilerProcess->disconnect(this);
    m_profilerProcess->kill();
    m_profilerProcess->deleteLater();
    m_profilerProcess = 0;
    emit abortLaunch(tr("Profiler aborted"));
}

BaseProfiler* BaseProfilerFactory::createProfiler(BaseInstance* instance, QObject* parent)
{
    return qobject_cast<BaseProfiler*>(createTool(instance, parent));
}
